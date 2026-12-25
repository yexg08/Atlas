use atlas_update::{Manifest, VerifiedManifest, package_digest, sign_manifest, verified_package, verify_manifest};
use ed25519_dalek::{SigningKey, VerifyingKey};
use semver::Version;
use std::{fs::{File, OpenOptions}, io::{self, Read, Write}, path::Path};
use zeroize::Zeroizing;

#[cfg(windows)]
use atlas_update::install;

fn input_error(message: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, message) }

fn read_bounded(path: &str, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit { return Err(input_error("input too large")); }
    Ok(bytes)
}

fn key_bytes(path: &str) -> io::Result<[u8; 32]> {
    let text = Zeroizing::new(if path == "-" {
        let mut bytes = Vec::new();
        io::stdin().take(129).read_to_end(&mut bytes)?;
        if bytes.len() > 128 { return Err(input_error("key input too large")); }
        bytes
    } else { read_bounded(path, 128)? });
    let text = std::str::from_utf8(&text).map_err(io::Error::other)?;
    let decoded = Zeroizing::new(hex::decode(text.trim()).map_err(io::Error::other)?);
    decoded.as_slice().try_into().map_err(|_| input_error("invalid key length"))
}

fn write_new(path: &str, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn installed_manifest(manifest: &str, signature: &str, allow_current: bool) -> io::Result<(VerifiedManifest, Version)> {
    let own = std::env::current_exe()?;
    let base = own.parent().ok_or_else(|| input_error("missing install directory"))?;
    let version = std::fs::read_to_string(base.join("atlas-version.txt"))?;
    let installed = Version::parse(version.trim()).map_err(io::Error::other)?;
    let public: [u8; 32] = hex::decode(include_str!("../../packaging/release-public.key").trim())
        .map_err(io::Error::other)?.try_into().map_err(|_| input_error("invalid embedded public key"))?;
    let key = VerifyingKey::from_bytes(&public).map_err(io::Error::other)?;
    let signature: [u8; 64] = read_bounded(signature, 64)?.try_into().map_err(|_| input_error("invalid signature length"))?;
    let platform = match std::env::consts::ARCH {
        "x86_64" => "windows-x64",
        "aarch64" => "windows-arm64",
        _ => return Err(input_error("unsupported architecture")),
    };
    let minimum = if allow_current { Version::new(0, 0, 0) } else { installed.clone() };
    let verified = verify_manifest(&read_bounded(manifest, 16 * 1024)?, &signature, &key, &minimum, platform)?;
    Ok((verified, installed))
}

fn run(args: &[String]) -> io::Result<()> {
    match args {
        [mode, secret, public_out] if mode == "public" => {
            let seed = Zeroizing::new(key_bytes(secret)?);
            let key = SigningKey::from_bytes(&seed);
            write_new(public_out, hex::encode(key.verifying_key().to_bytes()).as_bytes())?;
        }
        [mode, secret, version, platform, package, manifest_out, signature_out] if mode == "sign" => {
            let seed = Zeroizing::new(key_bytes(secret)?);
            let key = SigningKey::from_bytes(&seed);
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
        [mode, manifest, signature, directory] if mode == "verify-installed" => {
            let (verified, _) = installed_manifest(manifest, signature, false)?;
            let _package = verified_package(Path::new(directory), &verified)?;
            println!("Verified Atlas {}", verified.manifest().version);
        }
        [mode, manifest, signature] if mode == "inspect-installed" => {
            let (verified, _) = installed_manifest(manifest, signature, false)?;
            println!("{}", serde_json::to_string(verified.manifest()).map_err(io::Error::other)?);
        }
        [mode, manifest, signature] if mode == "inspect-available" => {
            let (verified, installed) = installed_manifest(manifest, signature, true)?;
            if verified.manifest().version > installed {
                println!("{}", serde_json::to_string(verified.manifest()).map_err(io::Error::other)?);
            }
        }
        #[cfg(windows)]
        [mode, manifest, signature, directory] if mode == "apply-installed" => {
            let (verified, _) = installed_manifest(manifest, signature, false)?;
            install::apply(Path::new(directory), &verified)?;
        }
        _ => return Err(input_error("usage: atlas-update public <secret> <public-out> | sign <secret> <version> <platform> <package> <manifest> <signature> | verify <public> <installed-version> <platform> <manifest> <signature> <directory> | verify-installed <manifest> <signature> <directory>")),
    }
    Ok(())
}

fn main() -> io::Result<()> {
    run(&std::env::args().skip(1).collect::<Vec<_>>())
}
