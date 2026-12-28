//! atajos escritos como texto (`Alt+F8`)

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hotkey {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    /// codigo de tecla de Windows
    pub key: u16,
}

fn key_of(name: &str) -> Option<u16> {
    let name = name.to_ascii_uppercase();
    if let Some(number) = name.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&number).then_some(0x6F + number);
    }
    let bytes = name.as_bytes();
    if bytes.len() == 1 && (bytes[0].is_ascii_digit() || bytes[0].is_ascii_uppercase()) {
        return Some(u16::from(bytes[0]));
    }
    Some(match name.as_str() {
        "INSERT" => 0x2D,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        "PAUSE" => 0x13,
        _ => return None,
    })
}

impl Hotkey {
    pub fn parse(text: &str) -> Option<Hotkey> {
        let mut hotkey = Hotkey::default();
        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => hotkey.control = true,
                "alt" => hotkey.alt = true,
                "shift" | "mayus" => hotkey.shift = true,
                _ if hotkey.key == 0 => hotkey.key = key_of(part)?,
                _ => return None,
            }
        }
        // una letra sola no puede ser atajo (no se podria escribir)
        let plain = !(hotkey.control || hotkey.alt);
        let function = (0x70..=0x87).contains(&hotkey.key);
        (hotkey.key != 0 && !(plain && !function)).then_some(hotkey)
    }

    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        for (on, name) in [(self.control, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")] {
            if on {
                parts.push(name.to_string());
            }
        }
        parts.push(match self.key {
            key @ 0x70..=0x87 => format!("F{}", key - 0x6F),
            0x2D => "Insert".into(),
            0x24 => "Home".into(),
            0x23 => "End".into(),
            0x21 => "PageUp".into(),
            0x22 => "PageDown".into(),
            0x13 => "Pause".into(),
            key => char::from_u32(u32::from(key)).unwrap_or('?').to_string(),
        });
        parts.join("+")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_read_and_written() {
        for text in ["Alt+F8", "Ctrl+Shift+S", "F9", "Ctrl+Alt+7", "Alt+Insert"] {
            assert_eq!(Hotkey::parse(text).unwrap().text(), text);
        }
        assert_eq!(Hotkey::parse(" alt + f8 "), Hotkey::parse("Alt+F8"));
        for text in ["", "S", "Shift+S", "Alt", "Alt+S+D", "Alt+F25", "Alt+Ñ"] {
            assert_eq!(Hotkey::parse(text), None, "{text}");
        }
    }
}
