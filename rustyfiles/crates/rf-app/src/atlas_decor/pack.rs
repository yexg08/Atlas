//! a whole decoration in one file to share it
//!
//! a pack comes from someone else so nothing in it is trusted (sizes are bounded and every picture
//! has to decode and gets a new name before it is written)

use std::path::Path;

use atlas_runtime::theme::Theme;
use serde::{Deserialize, Serialize};

use super::{Decor, MOST_ITEMS, render};

const MAGIC: &[u8] = b"ATLASPACK1\n";
const MOST_MANIFEST: usize = 256 * 1024;
const MOST_PICTURE: usize = 16 * 1024 * 1024;
const MOST_PACK: u64 = 48 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Manifest {
    #[serde(default)]
    theme: String,
    decor: String,
    #[serde(default)]
    files: Vec<Listed>,
}

#[derive(Serialize, Deserialize)]
struct Listed {
    name: String,
    size: usize,
}

/// what a pack brings once it has been checked
pub struct Opened {
    pub theme: Option<Theme>,
    pub decor: Decor,
}

fn assemble(theme: Option<&Theme>, decor: &Decor, pictures: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let manifest = Manifest {
        theme: theme.map(Theme::to_text).unwrap_or_default(),
        decor: toml::to_string(decor).map_err(|error| error.to_string())?,
        files: pictures.iter().map(|(name, bytes)| Listed { name: name.clone(), size: bytes.len() }).collect(),
    };
    let manifest = toml::to_string(&manifest).map_err(|error| error.to_string())?;
    let mut pack = MAGIC.to_vec();
    pack.extend_from_slice(&u32::try_from(manifest.len()).map_err(|_| "El pack es demasiado grande.")?.to_le_bytes());
    pack.extend_from_slice(manifest.as_bytes());
    pictures.iter().for_each(|(_, bytes)| pack.extend_from_slice(bytes));
    if pack.len() as u64 > MOST_PACK {
        return Err("El pack pasa de 48 MB.".into());
    }
    Ok(pack)
}

/// writes the decoration with its pictures to one file
pub fn export(target: &Path, theme: Option<&Theme>, decor: &Decor) -> Result<(), String> {
    let folder = super::pictures().ok_or("No se encontró la carpeta de Atlas.")?;
    let mut pictures: Vec<(String, Vec<u8>)> = Vec::new();
    for item in &decor.items {
        if item.file.starts_with("mascot.") || pictures.iter().any(|(name, _)| *name == item.file) {
            continue;
        }
        pictures.push((item.file.clone(), render::read_limited(&folder.join(&item.file))?));
    }
    std::fs::write(target, assemble(theme, decor, &pictures)?).map_err(|error| error.to_string())
}

/// the parts of a pack with each picture checked and renamed (nothing is written yet)
fn take_apart(pack: &[u8]) -> Result<(Opened, Vec<(String, Vec<u8>)>), String> {
    const BAD: &str = "Ese archivo no es un pack de Atlas o está dañado.";
    let rest = pack.strip_prefix(MAGIC).ok_or(BAD)?;
    let (length, rest) = rest.split_at_checked(4).ok_or(BAD)?;
    let length = u32::from_le_bytes(length.try_into().map_err(|_| BAD)?) as usize;
    if length > MOST_MANIFEST {
        return Err(BAD.into());
    }
    let (manifest, mut rest) = rest.split_at_checked(length).ok_or(BAD)?;
    let manifest: Manifest = toml::from_str(std::str::from_utf8(manifest).map_err(|_| BAD)?).map_err(|_| BAD)?;
    if manifest.files.len() > MOST_ITEMS {
        return Err(BAD.into());
    }
    let mut decor = Decor::parse(&manifest.decor).ok_or(BAD)?;
    let mut renamed = Vec::new();
    let mut pictures = Vec::new();
    for listed in &manifest.files {
        if listed.size > MOST_PICTURE {
            return Err(BAD.into());
        }
        let (bytes, after) = rest.split_at_checked(listed.size).ok_or(BAD)?;
        rest = after;
        render::decode(bytes)?;
        let extension = render::extension(bytes).ok_or(BAD)?;
        let name = format!("{:016x}.{extension}", super::fingerprint(bytes));
        renamed.push((listed.name.clone(), name.clone()));
        pictures.push((name, bytes.to_vec()));
    }
    // an item keeps only a picture that came in the pack or a mascot
    decor.items.retain_mut(|item| {
        if item.file.starts_with("mascot.") {
            return true;
        }
        renamed.iter().find(|(old, _)| *old == item.file).map(|(_, new)| item.file = new.clone()).is_some()
    });
    let theme = (manifest.theme.len() <= 4096).then(|| Theme::parse(&manifest.theme)).flatten();
    Ok((Opened { theme, decor }, pictures))
}

/// reads a pack and copies its pictures into the Decor folder
pub fn import(source: &Path) -> Result<Opened, String> {
    let meta = std::fs::metadata(source).map_err(|_| "No se pudo leer el archivo.")?;
    if !meta.is_file() || meta.len() > MOST_PACK {
        return Err("El pack pasa de 48 MB.".into());
    }
    let (opened, pictures) = take_apart(&std::fs::read(source).map_err(|_| "No se pudo leer el archivo.")?)?;
    let folder = super::pictures().ok_or("No se encontró la carpeta de Atlas.")?;
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    for (name, bytes) in pictures {
        let target = folder.join(name);
        if !target.is_file() {
            std::fs::write(target, bytes).map_err(|error| error.to_string())?;
        }
    }
    Ok(opened)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::Item;

    fn picture() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::from_pixel(3, 3, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn atlas_decor_pack_renames_and_checks_everything() {
        let item = |file: &str| Item { id: 1, file: file.into(), ..Item::default() };
        let decor = Decor { enabled: true, items: vec![item("aaaaaaaaaaaaaaaa.png"), item("mascot.mochi"), item("bbbbbbbbbbbbbbbb.png")], ..Decor::default() };
        let theme = Theme { accent: Some(0x123456), ..Theme::default() };
        let pack = assemble(Some(&theme), &decor, &[("aaaaaaaaaaaaaaaa.png".into(), picture())]).unwrap();
        let (opened, pictures) = take_apart(&pack).unwrap();
        let expected = format!("{:016x}.png", super::super::fingerprint(&picture()));
        // the item whose picture did not travel is dropped
        assert_eq!(opened.decor.items.iter().map(|i| i.file.as_str()).collect::<Vec<_>>(), [expected.as_str(), "mascot.mochi"]);
        assert_eq!(pictures.len(), 1);
        assert_eq!(opened.theme.and_then(|theme| theme.accent), Some(0x123456));
    }

    #[test]
    fn atlas_decor_pack_refuses_what_is_broken() {
        assert!(take_apart(b"hello").is_err());
        let decor = Decor::default();
        let bad = assemble(None, &decor, &[("x.png".into(), b"not a picture".to_vec())]).unwrap();
        assert!(take_apart(&bad).is_err());
        let good = assemble(None, &decor, &[("x.png".into(), picture())]).unwrap();
        assert!(take_apart(&good[..good.len() - 5]).is_err());
    }
}
