use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

pub mod check;
#[cfg(windows)]
pub mod install;

pub const MAX_MANIFEST: usize = 16 * 1024;
const DOMAIN: &[u8] = b"Atlas update manifest v1\0";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub product: String,
    pub version: Version,
    pub platform: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

pub struct VerifiedManifest(Manifest);

impl VerifiedManifest {
    pub fn manifest(&self) -> &Manifest { &self.0 }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn validate(manifest: &Manifest) -> io::Result<()> {
    if manifest.product != "Atlas"
        || !matches!(manifest.platform.as_str(), "windows-x64" | "windows-arm64")
        || manifest.file.len() > 180
        || !manifest.file.starts_with("Atlas-")
        || !manifest.file.ends_with(".exe")
        || !manifest.file.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        || manifest.size == 0
        || hex::decode(&manifest.sha256).map_or(true, |hash| hash.len() != 32)
    {
        return Err(invalid("invalid Atlas manifest"));
    }
    Ok(())
}

fn signed_payload(bytes: &[u8]) -> io::Result<Vec<u8>> {
    if bytes.is_empty() || bytes.len() > MAX_MANIFEST {
        return Err(invalid("invalid manifest length"));
    }
    let mut payload = DOMAIN.to_vec();
    payload.extend_from_slice(bytes);
    Ok(payload)
}

pub fn sign_manifest(manifest: &Manifest, key: &SigningKey) -> io::Result<(Vec<u8>, [u8; 64])> {
    validate(manifest)?;
    let bytes = serde_json::to_vec(manifest).map_err(io::Error::other)?;
    let signature = key.sign(&signed_payload(&bytes)?).to_bytes();
    Ok((bytes, signature))
}

pub fn verify_manifest(
    bytes: &[u8], signature: &[u8; 64], key: &VerifyingKey, installed: &Version, platform: &str,
) -> io::Result<VerifiedManifest> {
    key.verify_strict(&signed_payload(bytes)?, &Signature::from_bytes(signature))
        .map_err(|_| invalid("invalid release signature"))?;
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(io::Error::other)?;
    validate(&manifest)?;
    if manifest.version <= *installed || manifest.platform != platform {
        return Err(invalid("wrong platform or version"));
    }
    Ok(VerifiedManifest(manifest))
}

pub fn package_digest(file: &mut File) -> io::Result<(u64, String)> {
    let mut hash = Sha256::new();
    let mut size = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 { break; }
        size = size.checked_add(count as u64).ok_or_else(|| invalid("package too large"))?;
        hash.update(&buffer[..count]);
    }
    Ok((size, hex::encode(hash.finalize())))
}

/// open the verified package for reading and hold it against replacement on Windows
pub fn verified_package(directory: &Path, verified: &VerifiedManifest) -> io::Result<File> {
    let manifest = verified.manifest();
    let path = directory.join(&manifest.file);
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x0020_0000);
    }
    let mut file = options.open(&path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() != manifest.size {
        return Err(invalid("wrong package size or type"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(invalid("package is a reparse point"));
        }
    }
    let (size, digest) = package_digest(&mut file)?;
    if size != manifest.size || !digest.eq_ignore_ascii_case(&manifest.sha256) {
        return Err(invalid("package digest mismatch"));
    }
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Manifest {
        Manifest {
            product: "Atlas".into(), version: Version::new(1, 1, 0),
            platform: "windows-x64".into(), file: "Atlas-1.1.0-x64.exe".into(),
            size: 3, sha256: hex::encode(Sha256::digest(b"abc")),
        }
    }

    #[test]
    fn rejects_tampered_signatures_wrong_platform_and_rollback() {
        let secret = SigningKey::from_bytes(&[7; 32]);
        let key = secret.verifying_key();
        let (bytes, signature) = sign_manifest(&fixture(), &secret).unwrap();
        assert_eq!(verify_manifest(&bytes, &signature, &key, &Version::new(1, 0, 0), "windows-x64").unwrap().manifest(), &fixture());
        assert!(verify_manifest(&bytes, &signature, &key, &Version::new(1, 1, 0), "windows-x64").is_err());
        assert!(verify_manifest(&bytes, &signature, &key, &Version::new(1, 0, 0), "windows-arm64").is_err());
        let mut altered = bytes;
        altered[0] ^= 1;
        assert!(verify_manifest(&altered, &signature, &key, &Version::new(1, 0, 0), "windows-x64").is_err());
    }

    #[test]
    fn rejects_invalid_package_names_and_modified_packages() {
        let mut manifest = fixture();
        manifest.file = "../Atlas.exe".into();
        assert!(sign_manifest(&manifest, &SigningKey::from_bytes(&[7; 32])).is_err());
        let dir = std::env::temp_dir().join(format!("atlas-update-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let manifest = fixture();
        let key = SigningKey::from_bytes(&[7; 32]);
        let (bytes, signature) = sign_manifest(&manifest, &key).unwrap();
        let verified = verify_manifest(&bytes, &signature, &key.verifying_key(), &Version::new(1, 0, 0), "windows-x64").unwrap();
        let path = dir.join(&manifest.file);
        std::fs::write(&path, b"abc").unwrap();
        drop(verified_package(&dir, &verified).unwrap());
        std::fs::write(&path, b"xyz").unwrap();
        assert!(verified_package(&dir, &verified).is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
