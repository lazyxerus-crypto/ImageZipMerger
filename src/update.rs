//! Portable Windows updates. Never take a destination or a download URL from the network.
use anyhow::{ensure, Result};
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};
use tempfile::NamedTempFile;
const RELEASES: &str = "https://github.com/lazyxerus-crypto/ImageZipMerger/releases";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const STATE: &str = ".izm-update";
const FILES: [&str; 4] = [
    "ImageZipMerger.exe",
    "libvips-42.dll",
    "Rust-Licenses.txt",
    "THIRD-PARTY-LICENSE.txt",
];
const LIMIT: u64 = 96 * 1024 * 1024;
#[derive(serde::Deserialize)]
struct Envelope {
    manifest: String,
    signature: String,
}
#[derive(serde::Deserialize)]
struct Manifest {
    version: String,
    platform: String,
    name: String,
    size: u64,
    sha256: String,
}
fn verify(raw: &[u8], public: &str, current: &str) -> Result<Manifest> {
    let e: Envelope = serde_json::from_slice(raw)?;
    let mut key = [0; 32];
    hex::decode_to_slice(public.trim(), &mut key)?;
    VerifyingKey::from_bytes(&key)?.verify_strict(
        e.manifest.as_bytes(),
        &Signature::from_slice(&hex::decode(e.signature)?)?,
    )?;
    let m: Manifest = serde_json::from_str(&e.manifest)?;
    let v = semver::Version::parse(&m.version)?;
    ensure!(v.pre.is_empty() && v.build.is_empty() && v > semver::Version::parse(current)?);
    ensure!(
        m.platform == "windows-x86_64"
            && m.name == format!("ImageZipMerger-{v}-win64.zip")
            && (1..=LIMIT).contains(&m.size)
    );
    Ok(m)
}
fn unpack(m: &Manifest, bytes: &[u8], root: &Path) -> Result<Vec<NamedTempFile>> {
    ensure!(bytes.len() as u64 == m.size && hex::encode(Sha256::digest(bytes)) == m.sha256);
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let prefix = format!("ImageZipMerger-{}/", m.version);
    ensure!(archive.len() == 4 || (archive.len() == 5 && archive.by_name(&prefix)?.is_dir()));
    let mut files = vec![];
    let mut left = LIMIT * 3;
    for name in FILES {
        let mut entry = archive.by_name(&format!("{prefix}{name}"))?;
        ensure!(entry.is_file() && !entry.is_symlink() && entry.size() > 0 && entry.size() <= left);
        let mut tmp = NamedTempFile::new_in(root)?;
        let size = entry.size();
        ensure!(std::io::copy(&mut entry.by_ref().take(size + 1), &mut tmp)? == size);
        left -= size;
        tmp.as_file().sync_all()?;
        files.push(tmp)
    }
    Ok(files)
}
fn read(r: impl Read, max: u64) -> Result<Vec<u8>> {
    let mut b = vec![];
    r.take(max + 1).read_to_end(&mut b)?;
    ensure!(b.len() as u64 <= max);
    Ok(b)
}
fn put(path: &Path, b: &[u8]) -> Result<()> {
    let mut f = NamedTempFile::new_in(path.parent().unwrap())?;
    f.write_all(b)?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    Ok(())
}
fn regular(path: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    let m = path.symlink_metadata()?;
    ensure!(m.is_file() && m.file_attributes() & 0x400 == 0);
    Ok(())
}
fn state(root: &Path) -> Result<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    let dir = root.join(STATE);
    if !dir.try_exists()? {
        fs::create_dir(&dir)?;
        File::create_new(dir.join("instances.lock"))?;
        File::create_new(dir.join("worker.lock"))?;
    }
    let meta = dir.symlink_metadata()?;
    ensure!(meta.is_dir() && meta.file_attributes() & 0x400 == 0);
    for name in ["instances.lock", "worker.lock"] {
        regular(&dir.join(name))?;
    }
    Ok(dir)
}
fn lock(dir: &Path, name: &str, shared: bool) -> Result<File> {
    let f = File::options()
        .read(true)
        .write(true)
        .open(dir.join(name))?;
    if shared {
        f.try_lock_shared()?
    } else {
        f.try_lock()?
    }
    Ok(f)
}
fn backup(dir: &Path, i: usize) -> PathBuf {
    dir.join(format!("backup-{i}"))
}
fn clear(dir: &Path) {
    for i in 0..4 {
        let _ = fs::remove_file(backup(dir, i));
    }
    for name in [
        "package.zip",
        "update.json",
        FILES[0],
        FILES[1],
        "installed",
    ] {
        let _ = fs::remove_file(dir.join(name));
    }
}
fn check(root: &Path, dir: &Path) -> Result<File> {
    let _owner = lock(dir, "worker.lock", false)?;
    if dir.join("pending").try_exists()? {
        ensure!(fs::read_to_string(dir.join("installed"))? == VERSION);
        fs::remove_file(dir.join("pending"))?;
    }
    clear(dir);
    let agent = ureq::AgentBuilder::new()
        .tls_connector(std::sync::Arc::new(native_tls::TlsConnector::new()?))
        .https_only(true)
        .timeout(Duration::from_secs(90))
        .build();
    let get =
        |url: String, max| -> Result<Vec<u8>> { read(agent.get(&url).call()?.into_reader(), max) };
    let raw = get(format!("{RELEASES}/latest/download/update.json"), 16384)?;
    let m = verify(&raw, include_str!("update.pub"), VERSION)?;
    let bytes = get(
        format!("{RELEASES}/download/v{}/{}", m.version, m.name),
        m.size,
    )?;
    drop(unpack(&m, &bytes, dir)?);
    put(&dir.join("package.zip"), &bytes)?;
    put(&dir.join("update.json"), &raw)?;
    for name in &FILES[..2] {
        put(&dir.join(name), &fs::read(root.join(name))?)?;
    }
    Ok(_owner)
}
pub struct Session {
    _instance: File,
    ready: std::sync::mpsc::Receiver<(PathBuf, File)>,
}
impl Session {
    pub fn start() -> Result<Self> {
        let exe = std::env::current_exe()?;
        let root = exe.parent().unwrap().to_owned();
        ensure!(exe.file_name().unwrap() == FILES[0]);
        for name in FILES {
            regular(&root.join(name))?;
        }
        let dir = state(&root)?;
        let instance = lock(&dir, "instances.lock", true)?;
        let (tx, ready) = std::sync::mpsc::channel();
        thread::Builder::new().spawn(move || {
            if let Ok(owner) = check(&root, &dir) {
                let _ = tx.send((dir, owner));
            }
        })?;
        Ok(Self {
            _instance: instance,
            ready,
        })
    }
    pub fn finish(self) {
        if let Ok((dir, _owner)) = self.ready.try_recv() {
            let _ = Command::new(dir.join(FILES[0]))
                .current_dir(&dir)
                .arg("--apply-update")
                .arg(std::process::id().to_string())
                .spawn();
        }
    }
}
fn replace(root: &Path, dir: &Path, files: Vec<NamedTempFile>, version: &str) -> Result<()> {
    ensure!(!dir.join("pending").try_exists()? && !dir.join("installed").try_exists()?);
    for (i, name) in FILES.iter().enumerate() {
        let path = root.join(name);
        regular(&path)?;
        ensure!(!path.metadata()?.permissions().readonly());
        put(&backup(dir, i), &fs::read(path)?)?;
    }
    put(&dir.join("pending"), VERSION.as_bytes())?;
    let mut changed = 0;
    let result = (|| -> Result<()> {
        // Install the executable last.
        for (i, tmp) in files.into_iter().enumerate().rev() {
            let hash = Sha256::digest(fs::read(tmp.path())?);
            tmp.persist(root.join(FILES[i]))?;
            changed += 1;
            ensure!(hash == Sha256::digest(fs::read(root.join(FILES[i]))?));
        }
        put(&dir.join("installed"), version.as_bytes())
    })();
    if result.is_err() {
        for i in (4 - changed)..4 {
            put(&root.join(FILES[i]), &fs::read(backup(dir, i))?)?;
        }
        fs::remove_file(dir.join("pending"))?;
    }
    result
}
pub fn apply() -> Result<()> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    let exe = std::env::current_exe()?;
    let dir = exe.parent().unwrap();
    ensure!(dir.file_name().unwrap() == STATE);
    let root = dir.parent().unwrap();
    ensure!(state(root)? == dir);
    let pid = std::env::args().nth(2).unwrap_or_default().parse()?;
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !handle.is_null() {
            let status = WaitForSingleObject(handle, 15000);
            CloseHandle(handle);
            ensure!(status == WAIT_OBJECT_0)
        }
    }
    let _exclusive = lock(dir, "instances.lock", false)?;
    let _worker = lock(dir, "worker.lock", false)?;
    let raw = read(File::open(dir.join("update.json"))?, 16384)?;
    let m = verify(&raw, include_str!("update.pub"), VERSION)?;
    let bytes = read(File::open(dir.join("package.zip"))?, m.size)?;
    let files = unpack(&m, &bytes, dir)?;
    replace(root, dir, files, &m.version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    fn package(bad: bool) -> Result<(Manifest, Vec<u8>)> {
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        for name in FILES {
            let path = if bad && name == FILES[2] {
                "../escape"
            } else {
                name
            };
            zip.start_file(
                format!("ImageZipMerger-3.0.0/{path}"),
                zip::write::SimpleFileOptions::default(),
            )?;
            zip.write_all(b"new")?;
        }
        let b = zip.finish()?.into_inner();
        Ok((
            Manifest {
                version: "3.0.0".into(),
                platform: "windows-x86_64".into(),
                name: "ImageZipMerger-3.0.0-win64.zip".into(),
                size: b.len() as u64,
                sha256: hex::encode(Sha256::digest(&b)),
            },
            b,
        ))
    }
    #[test]
    fn signed_stable_only() -> Result<()> {
        let k = SigningKey::from_bytes(&[7; 32]);
        let public = hex::encode(k.verifying_key().to_bytes());
        let sign = |v: &str, p: &str| {
            let manifest=serde_json::json!({"version":v,"platform":p,"name":format!("ImageZipMerger-{v}-win64.zip"),"size":10,"sha256":"abcd"}).to_string();
            let signature = hex::encode(k.sign(manifest.as_bytes()).to_bytes());
            serde_json::json!({"manifest":manifest,"signature":signature}).to_string()
        };
        let s = sign("3.0.0", "windows-x86_64");
        verify(s.as_bytes(), &public, "2.2.0")?;
        for v in ["3.0.0", "3.1.0"] {
            assert!(verify(s.as_bytes(), &public, v).is_err())
        }
        for invalid in [
            s.replace("abcd", "abce"),
            sign("3.0.0-beta", "windows-x86_64"),
            sign("3.0.0", "arm64"),
        ] {
            assert!(verify(invalid.as_bytes(), &public, "2.2.0").is_err())
        }
        Ok(())
    }
    #[test]
    fn invalid_packages() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let (m, b) = package(true)?;
        assert!(unpack(&m, &b, root).is_err());
        let (m, mut b) = package(false)?;
        assert!(unpack(&m, &b[..b.len() - 1], root).is_err());
        b[4] ^= 1;
        assert!(unpack(&m, &b, root).is_err());
        assert!(root.read_dir()?.next().is_none());
        Ok(())
    }
    #[test]
    fn rollback_and_busy_instances() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let dir = state(root)?;
        let session = lock(&dir, "instances.lock", true)?;
        let other = lock(&dir, "instances.lock", true)?;
        drop(session);
        assert!(lock(&dir, "instances.lock", false).is_err());
        drop(other);
        let _exclusive = lock(&dir, "instances.lock", false)?;
        for name in FILES {
            fs::write(root.join(name), "old")?
        }
        fs::write(root.join("original.zip"), "personal")?;
        let (m, b) = package(false)?;
        let busy = File::options()
            .read(true)
            .share_mode(1)
            .open(root.join(FILES[0]))?;
        assert!(replace(root, &dir, unpack(&m, &b, &dir)?, &m.version).is_err());
        drop(busy);
        for name in FILES {
            assert_eq!(fs::read(root.join(name))?, b"old");
        }
        put(&dir.join("pending"), b"interrupted")?;
        assert!(replace(root, &dir, unpack(&m, &b, &dir)?, &m.version).is_err());
        fs::remove_file(dir.join("pending"))?;
        replace(root, &dir, unpack(&m, &b, &dir)?, &m.version)?;
        for (i, name) in FILES.iter().enumerate() {
            assert_eq!(fs::read(root.join(name))?, b"new");
            assert_eq!(fs::read(backup(&dir, i))?, b"old");
        }
        assert_eq!(fs::read(root.join("original.zip"))?, b"personal");
        Ok(())
    }
}
