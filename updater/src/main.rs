use atlas_update::{Manifest, package_digest, sign_manifest, verified_package, verify_manifest};
use ed25519_dalek::{SigningKey, VerifyingKey};
use semver::Version;
use std::{fs::{File, OpenOptions}, io::{self, Read, Write}, path::Path};

fn input_error(message: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, message) }

fn read_bounded(path: &str, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit { return Err(input_error("input too large")); }
    Ok(bytes)
}

fn key_bytes(path: &str) -> io::Result<[u8; 32]> {
    let text = read_bounded(path, 128)?;
    let text = std::str::from_utf8(&text).map_err(io::Error::other)?;
    hex::decode(text.trim()).map_err(io::Error::other)?.try_into().map_err(|_| input_error("invalid key length"))
}

fn write_new(path: &str, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn run(args: &[String]) -> io::Result<()> {
    match args {
        [mode, secret, version, platform, package, manifest_out, signature_out] if mode == "sign" => {
            let key = SigningKey::from_bytes(&key_bytes(secret)?);
            let path = Path::new(package);
            let mut file = File::open(path)?;
            let (size, sha256) = package_digest(&mut file)?;
            let manifest = Manifest {
                product: "Atlas".into(), version: Version::parse(version).map_err(io::Error::other)?,
                platform: platform.clone(), file: path.file_name().and_then(|name| name.to_str()).ok_or_else(|| input_error("invalid package name"))?.into(),
                size, sha256,
            };
            let (bytes, signature) = sign_manifest(&manifest, &key)?;
            write_new(manifest_out, &bytes)?;
            write_new(signature_out, &signature)?;
        }
        [mode, public, installed, platform, manifest, signature, directory] if mode == "verify" => {
            let key = VerifyingKey::from_bytes(&key_bytes(public)?).map_err(io::Error::other)?;
            let installed = Version::parse(installed).map_err(io::Error::other)?;
            let signature: [u8; 64] = read_bounded(signature, 64)?.try_into().map_err(|_| input_error("invalid signature length"))?;
            let verified = verify_manifest(&read_bounded(manifest, 16 * 1024)?, &signature, &key, &installed, platform)?;
            let _package = verified_package(Path::new(directory), &verified)?;
            println!("Verified Atlas {}", verified.manifest().version);
        }
        _ => return Err(input_error("usage: atlas-update sign <secret> <version> <platform> <package> <manifest> <signature> | verify <public> <installed-version> <platform> <manifest> <signature> <directory>")),
    }
    Ok(())
}

fn main() -> io::Result<()> {
    run(&std::env::args().skip(1).collect::<Vec<_>>())
}
