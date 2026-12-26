use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("espidf") {
        return;
    }
    embuild::espidf::sysenv::output();
    println!("cargo:rerun-if-env-changed=WAYDIAL_OTA_SIGNING_KEY");
    println!("cargo:rerun-if-env-changed=WAYDIAL_OTA_PUBLIC_KEY");
    let public_key = if let Some(path) = env::var_os("WAYDIAL_OTA_PUBLIC_KEY") {
        let path = PathBuf::from(path);
        println!("cargo:rerun-if-changed={}", path.display());
        fs::read(path).expect("read the WayDial OTA public key")
    } else {
        let key = PathBuf::from(
            env::var_os("WAYDIAL_OTA_SIGNING_KEY").unwrap_or_else(|| ".ota/ota-signing.pem".into()),
        );
        println!("cargo:rerun-if-changed={}", key.display());
        let output = Command::new("openssl")
            .args([
                "ec",
                "-pubout",
                "-outform",
                "DER",
                "-conv_form",
                "uncompressed",
                "-in",
            ])
            .arg(key)
            .output()
            .expect("run OpenSSL");
        assert!(
            output.status.success(),
            "export the OTA public key with build-ble.sh or set WAYDIAL_OTA_PUBLIC_KEY"
        );
        output.stdout
    };
    let point = public_key
        .get(public_key.len().saturating_sub(65)..)
        .filter(|point| point.len() == 65 && point[0] == 4)
        .expect("expected an uncompressed P-256 public key");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(out.join("ota_public_key.bin"), point).expect("write OTA public key");
}
