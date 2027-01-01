//! Release tooling only. The seed is supplied through stdin by tools/sign.ps1.
use anyhow::{ensure, Result};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};
fn main() -> Result<()> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let mut bytes = [0; 32];
    hex::decode_to_slice(line.trim(), &mut bytes)?;
    let key = SigningKey::from_bytes(&bytes);
    let public = hex::encode(key.verifying_key().to_bytes());
    let trust = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/update.pub");
    let mut a = std::env::args().skip(1);
    let file = a.next().unwrap();
    if file == "--init" {
        ensure!(!trust.exists(), "trust anchor already exists");
        fs::write(trust, public)?;
        return Ok(());
    }
    ensure!(
        fs::read_to_string(&trust)?.trim() == public,
        "wrong signing key"
    );
    let path = PathBuf::from(file);
    let version = env!("CARGO_PKG_VERSION");
    let name = format!("ImageZipMerger-{version}-win64.zip");
    ensure!(
        path.file_name().unwrap() == name.as_str(),
        "wrong version or filename"
    );
    let payload = fs::read(&path)?;
    let manifest=serde_json::json!({"version":version,"platform":"windows-x86_64","name":name,"size":payload.len(),"sha256":hex::encode(Sha256::digest(payload))}).to_string();
    let signature = hex::encode(key.sign(manifest.as_bytes()).to_bytes());
    fs::write(
        path.with_file_name("update.json"),
        serde_json::to_vec(&serde_json::json!({"manifest":manifest,"signature":signature}))?,
    )?;
    Ok(())
}
