use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use sha2::{Digest, Sha256};

pub const HEADER_SIZE: usize = 104;
pub const SLOT_SIZE: usize = 0x300000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Reject {
    Header = 1,
    Signature = 2,
    Slot = 3,
    Write = 4,
    Digest = 5,
    Image = 6,
    Boot = 7,
    Overflow = 8,
}

pub struct Manifest {
    pub length: usize,
    expected_digest: [u8; 32],
}

impl Manifest {
    pub fn verify(header: &[u8; HEADER_SIZE], public_key: &[u8]) -> Result<Self, Reject> {
        if &header[..4] != b"MNV1" {
            return Err(Reject::Header);
        }
        let length = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        if length < 4096 {
            return Err(Reject::Header);
        }
        if length > SLOT_SIZE {
            return Err(Reject::Slot);
        }
        let signature = Signature::from_slice(&header[40..]).map_err(|_| Reject::Signature)?;
        let key = VerifyingKey::from_sec1_bytes(public_key).map_err(|_| Reject::Signature)?;
        key.verify(&header[..40], &signature)
            .map_err(|_| Reject::Signature)?;
        Ok(Self {
            length,
            expected_digest: header[8..40].try_into().unwrap(),
        })
    }

    pub fn matches_image(&self, count: usize, hash: Sha256) -> bool {
        let actual: [u8; 32] = hash.finalize().into();
        count == self.length && actual == self.expected_digest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{signature::Signer, SigningKey};

    #[test]
    fn checks_signed_manifest_and_full_image() {
        let key = SigningKey::from_slice(&[42; 32]).unwrap();
        let image = [0x5b; 4096];
        let hash = Sha256::new_with_prefix(image);
        let mut header = [0; HEADER_SIZE];
        header[..4].copy_from_slice(b"MNV1");
        header[4..8].copy_from_slice(&(image.len() as u32).to_le_bytes());
        header[8..40].copy_from_slice(&hash.clone().finalize());
        let signature: Signature = key.sign(&header[..40]);
        header[40..].copy_from_slice(&signature.to_bytes());
        let public = key.verifying_key().to_encoded_point(false);
        let manifest = Manifest::verify(&header, public.as_bytes()).unwrap();
        assert!(manifest.matches_image(image.len(), hash.clone()));
        assert!(!manifest.matches_image(image.len() - 1, hash));
        assert!(!manifest.matches_image(image.len(), Sha256::new_with_prefix([0; 4096])));
        header[8] ^= 1;
        assert!(matches!(
            Manifest::verify(&header, public.as_bytes()),
            Err(Reject::Signature)
        ));
    }
}
