//! que juego es un programa (por la carpeta donde esta instalado)

use serde::Deserialize;

use crate::settings::OwnGame;

/// pares de clave y valor de los archivos de texto de Steam
fn pairs(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for line in text.lines() {
        let mut words = Vec::new();
        let mut word: Option<String> = None;
        let mut letters = line.chars();
        while let Some(letter) = letters.next() {
            match (&mut word, letter) {
                (Some(_), '"') => words.extend(word.take()),
                (Some(word), '\\') => word.extend(letters.next()),
                (Some(word), other) => word.push(other),
                (None, '"') => word = Some(String::new()),
                (None, _) => {}
            }
        }
        if let [key, value] = words.as_slice() {
            found.push((key.to_ascii_lowercase(), value.clone()));
        }
    }
    found
}

/// las carpetas de juegos que dice `libraryfolders.vdf`
pub fn steam_folders(text: &str) -> Vec<String> {
    pairs(text).into_iter().filter(|(key, _)| key == "path").map(|(_, value)| value).collect()
}

/// carpeta y nombre de un `appmanifest`
pub fn steam_game(text: &str) -> Option<(String, String)> {
    let pairs = pairs(text);
    let find = |wanted: &str| pairs.iter().find(|(key, _)| key == wanted).map(|(_, value)| value.clone());
    Some((find("installdir")?, find("name")?))
}

/// carpeta y nombre de un manifiesto de Epic
pub fn epic_game(text: &str) -> Option<(String, String)> {
    #[derive(Deserialize)]
    struct Item {
        #[serde(rename = "InstallLocation")]
        folder: String,
        #[serde(rename = "DisplayName")]
        name: String,
    }
    serde_json::from_str::<Item>(text.trim_start_matches('\u{feff}')).ok().map(|item| (item.folder, item.name))
}

/// programas que estan en carpetas de juegos y no lo son
const NOT_GAMES: [&str; 13] = [
    "steam.exe", "steamwebhelper.exe", "wallpaper32.exe", "wallpaper64.exe", "epicgameslauncher.exe", "riotclientservices.exe", "riot client.exe", "unitycrashhandler64.exe",
    "crashreportclient.exe", "easyanticheat_eos_setup.exe", "vrserver.exe", "robloxstudiobeta.exe", "gamebar.exe",
];

/// juegos que se conocen por su programa
const KNOWN: [(&str, &str); 8] = [
    ("robloxplayerbeta.exe", "Roblox"),
    ("fortniteclient-win64-shipping.exe", "Fortnite"),
    ("cs2.exe", "Counter-Strike 2"),
    ("valorant-win64-shipping.exe", "VALORANT"),
    ("league of legends.exe", "League of Legends"),
    ("minecraft.windows.exe", "Minecraft"),
    ("gta5.exe", "Grand Theft Auto V"),
    ("osu!.exe", "osu!"),
];

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    /// carpeta en minusculas (con barra al final) y nombre
    folders: Vec<(String, String)>,
    own: Vec<OwnGame>,
}

fn normal(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

impl Catalog {
    pub fn new(folders: impl IntoIterator<Item = (String, String)>, own: Vec<OwnGame>) -> Self {
        let mut folders: Vec<(String, String)> =
            folders.into_iter().filter(|(folder, name)| folder.len() > 3 && !name.trim().is_empty()).map(|(folder, name)| (normal(&folder) + "\\", name)).collect();
        // la carpeta mas precisa manda
        folders.sort_by_key(|(folder, _)| std::cmp::Reverse(folder.len()));
        Self { folders, own }
    }

    pub fn set_own(&mut self, own: Vec<OwnGame>) {
        self.own = own;
    }

    /// el nombre del juego de un programa (`None` si no es un juego conocido)
    pub fn name_of(&self, path: &str) -> Option<String> {
        let path = normal(path);
        let exe = path.rsplit('\\').next().unwrap_or_default();
        if let Some(own) = self.own.iter().find(|game| game.exe.eq_ignore_ascii_case(exe)) {
            return (!own.never).then(|| own.name.clone());
        }
        if NOT_GAMES.contains(&exe) {
            return None;
        }
        if let Some((_, name)) = KNOWN.iter().find(|(known, _)| *known == exe) {
            return Some((*name).to_string());
        }
        if let Some((_, name)) = self.folders.iter().find(|(folder, _)| path.starts_with(folder.as_str())) {
            return Some(name.clone());
        }
        if matches!(exe, "javaw.exe" | "java.exe") && path.contains("minecraft") {
            return Some("Minecraft".into());
        }
        // carpetas donde cada juego tiene la suya
        ["\\steamapps\\common\\", "\\xboxgames\\", "\\riot games\\"].into_iter().find_map(|parent| {
            let (_, rest) = path.split_once(parent)?;
            let (folder, _) = rest.split_once('\\')?;
            (!folder.is_empty() && !folder.starts_with("riot client")).then(|| titled(folder))
        })
    }

    /// la persona dijo que este programa no es un juego
    pub fn refused(&self, path: &str) -> bool {
        let path = normal(path);
        let exe = path.rsplit('\\').next().unwrap_or_default();
        NOT_GAMES.contains(&exe) || self.own.iter().any(|game| game.never && game.exe.eq_ignore_ascii_case(exe))
    }
}

fn titled(name: &str) -> String {
    name.split(' ')
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
        })
        .collect::<Vec<String>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_and_epic_files_are_read() {
        let folders = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\"D:\\\\Juegos\"\n\t}\n}";
        assert_eq!(steam_folders(folders), ["C:\\Program Files (x86)\\Steam", "D:\\Juegos"]);
        let game = "\"AppState\"\n{\n\t\"appid\"\t\"730\"\n\t\"name\"\t\"Hades \\\"II\\\"\"\n\t\"installdir\"\t\"Hades II\"\n}";
        assert_eq!(steam_game(game), Some(("Hades II".into(), "Hades \"II\"".into())));
        assert_eq!(steam_game("\"name\" \"x"), None);
        assert_eq!(epic_game(r#"{"InstallLocation":"D:\\Epic\\Hades","DisplayName":"Hades","Otro":1}"#), Some(("D:\\Epic\\Hades".into(), "Hades".into())));
        assert_eq!(epic_game("{}"), None);
    }

    #[test]
    fn a_program_becomes_its_game() {
        let own = vec![
            OwnGame { exe: "mio.exe".into(), name: "Mi juego".into(), never: false },
            OwnGame { exe: "editor.exe".into(), name: String::new(), never: true },
        ];
        let catalog = Catalog::new([("D:\\Juegos\\steamapps\\common\\Hades II".to_string(), "Hades II".to_string())], own);
        let name = |path: &str| catalog.name_of(path);
        assert_eq!(name("d:/juegos/steamapps/common/hades ii/Ship/Hades2.exe").as_deref(), Some("Hades II"));
        // la carpeta de al lado no se confunde
        assert_eq!(name("D:\\Juegos\\steamapps\\common\\Hades III\\a.exe").as_deref(), Some("Hades Iii"));
        assert_eq!(name("C:\\x\\RobloxPlayerBeta.exe").as_deref(), Some("Roblox"));
        assert_eq!(name("C:\\otro\\MIO.exe").as_deref(), Some("Mi juego"));
        assert_eq!(name("C:\\steamapps\\common\\cosa\\editor.exe"), None);
        assert_eq!(name("C:\\steamapps\\common\\wallpaper_engine\\wallpaper64.exe"), None);
        assert_eq!(name("C:\\Windows\\notepad.exe"), None);
        assert!(catalog.refused("C:\\a\\editor.exe") && !catalog.refused("C:\\a\\mio.exe"));
    }
}
