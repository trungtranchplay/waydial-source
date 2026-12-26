use esp_idf_svc::sys;
use sha2::{Digest, Sha256};
use std::{mem, ptr};
use waydial_firmware::{
    package::{Manifest, Reject, HEADER_SIZE},
    screen::Update,
};

const UPDATE_KEY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ota_public_key.bin"));

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Header {
        bytes: [u8; HEADER_SIZE],
        used: usize,
    },
    Receiving(Download),
    Verified {
        partition: sys::esp_partition_subtype_t,
        size: usize,
    },
    Restarting {
        at: u64,
        size: usize,
    },
    Failed(Reject),
}

struct Download {
    handle: Option<sys::esp_ota_handle_t>,
    partition: sys::esp_partition_subtype_t,
    manifest: Manifest,
    sha256: Sha256,
    written: usize,
}

impl Drop for Download {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            // The handle is only live between a successful esp_ota_begin and esp_ota_end.
            unsafe { sys::esp_ota_abort(handle) };
        }
    }
}

#[derive(Default)]
pub struct Ota {
    phase: Phase,
}

impl Ota {
    pub fn control(&mut self, operation: u8, now: u64) {
        if matches!(self.phase, Phase::Restarting { .. }) {
            return;
        }
        match operation {
            1 => {
                self.phase = Phase::Header {
                    bytes: [0; HEADER_SIZE],
                    used: 0,
                }
            }
            2 if matches!(self.phase, Phase::Receiving(_)) => {
                if let Phase::Receiving(download) = mem::take(&mut self.phase) {
                    self.phase = download.finish();
                }
            }
            3 => {
                if let Phase::Verified { partition, size } = self.phase {
                    // ESP-IDF owns the partition table for the lifetime of the program.
                    let target = unsafe {
                        sys::esp_partition_find_first(
                            sys::esp_partition_type_t_ESP_PARTITION_TYPE_APP,
                            partition,
                            ptr::null(),
                        )
                    };
                    if target.is_null()
                        || unsafe { sys::esp_ota_set_boot_partition(target) } != sys::ESP_OK
                    {
                        self.phase = Phase::Failed(Reject::Boot);
                    } else {
                        self.phase = Phase::Restarting {
                            at: now + 1300,
                            size,
                        };
                    }
                }
            }
            4 => self.phase = Phase::Idle,
            _ => {}
        }
    }

    pub fn append(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        match &mut self.phase {
            Phase::Header {
                bytes: header,
                used,
            } => {
                if bytes.len() > header.len() - *used {
                    self.phase = Phase::Failed(Reject::Header);
                    return;
                }
                header[*used..*used + bytes.len()].copy_from_slice(bytes);
                *used += bytes.len();
                if *used == header.len() {
                    self.phase = match Download::open(header) {
                        Ok(download) => Phase::Receiving(download),
                        Err(reject) => Phase::Failed(reject),
                    };
                }
            }
            Phase::Receiving(download) => {
                if let Err(reject) = download.append(bytes) {
                    self.phase = Phase::Failed(reject);
                }
            }
            _ => {}
        }
    }

    pub fn disconnect(&mut self) {
        if !matches!(self.phase, Phase::Restarting { .. }) {
            self.phase = Phase::Idle;
        }
    }

    pub fn update(&self) -> Update {
        match &self.phase {
            Phase::Idle => Update::Idle,
            Phase::Header { .. } => Update::Progress(0),
            Phase::Receiving(d) => Update::Progress((100 * d.written / d.manifest.length) as u8),
            Phase::Verified { .. } => Update::Progress(100),
            Phase::Restarting { .. } => Update::Restarting,
            Phase::Failed(_) => Update::Failed,
        }
    }

    pub fn reboot_due(&self, now: u64) -> bool {
        matches!(self.phase, Phase::Restarting { at, .. } if now >= at)
    }

    pub fn status(&self) -> [u8; 12] {
        let (phase, error, written, size) = match &self.phase {
            Phase::Idle => (0, 0, 0, 0),
            Phase::Header { .. } => (1, 0, 0, 0),
            Phase::Receiving(d) => (2, 0, d.written, d.manifest.length),
            Phase::Verified { size, .. } => (3, 0, *size, *size),
            Phase::Restarting { size, .. } => (4, 0, *size, *size),
            Phase::Failed(reason) => (5, *reason as u8, 0, 0),
        };
        let mut value = [1, phase, error, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        value[4..8].copy_from_slice(&(written as u32).to_le_bytes());
        value[8..12].copy_from_slice(&(size as u32).to_le_bytes());
        value
    }
}

impl Download {
    fn open(header: &[u8; HEADER_SIZE]) -> Result<Self, Reject> {
        let manifest = Manifest::verify(header, UPDATE_KEY)?;
        let target = unsafe { sys::esp_ota_get_next_update_partition(ptr::null()) };
        // A non-null pointer refers to an immutable descriptor owned by ESP-IDF.
        let partition = unsafe { target.as_ref() }.ok_or(Reject::Slot)?;
        if manifest.length > partition.size as usize {
            return Err(Reject::Slot);
        }
        let mut handle = 0;
        let status = unsafe {
            sys::esp_ota_begin(
                target,
                sys::OTA_WITH_SEQUENTIAL_WRITES as usize,
                &mut handle,
            )
        };
        if status != sys::ESP_OK {
            return Err(Reject::Slot);
        }
        log::info!("OTA receiving {} signed bytes", manifest.length);
        Ok(Self {
            handle: Some(handle),
            partition: partition.subtype,
            manifest,
            sha256: Sha256::new(),
            written: 0,
        })
    }

    fn append(&mut self, bytes: &[u8]) -> Result<(), Reject> {
        if bytes.len() > self.manifest.length - self.written {
            return Err(Reject::Overflow);
        }
        let handle = self.handle.ok_or(Reject::Write)?;
        // ESP-IDF consumes the input synchronously and never retains the slice.
        let result = unsafe { sys::esp_ota_write(handle, bytes.as_ptr().cast(), bytes.len()) };
        if result != sys::ESP_OK {
            return Err(Reject::Write);
        }
        self.sha256.update(bytes);
        self.written += bytes.len();
        Ok(())
    }

    fn finish(mut self) -> Phase {
        if !self
            .manifest
            .matches_image(self.written, mem::take(&mut self.sha256))
        {
            return Phase::Failed(Reject::Digest);
        }
        let Some(handle) = self.handle.take() else {
            return Phase::Failed(Reject::Write);
        };
        // esp_ota_end releases the handle even if validation fails.
        if unsafe { sys::esp_ota_end(handle) } != sys::ESP_OK {
            return Phase::Failed(Reject::Image);
        }
        log::info!("OTA image verified");
        Phase::Verified {
            partition: self.partition,
            size: self.written,
        }
    }
}
