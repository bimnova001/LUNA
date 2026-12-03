//! Tiny built-in Thai/English tables (no external i18n dependency).

use bim_core::types::Language;

pub fn t(lang: Language, key: &str) -> &str {
    let table = match lang {
        Language::Th => TH,
        Language::En => EN,
    };
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .unwrap_or(key)
}

const TH: &[(&str, &str)] = &[
    ("tray.tooltip", "LUNA"),
    ("tray.pause", "หยุดชั่วคราว"),
    ("tray.resume", "เล่นต่อ"),
    ("tray.toggle_spanning", "สลับโหมดต่อจอ"),
    ("tray.quit", "ออก"),
];

const EN: &[(&str, &str)] = &[
    ("tray.tooltip", "LUNA"),
    ("tray.pause", "Pause"),
    ("tray.resume", "Resume"),
    ("tray.toggle_spanning", "Toggle spanning"),
    ("tray.quit", "Quit"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use bim_core::types::Language;

    #[test]
    fn thai_is_default_table() {
        assert_eq!(t(Language::Th, "tray.quit"), "ออก");
        assert_eq!(t(Language::Th, "tray.pause"), "หยุดชั่วคราว");
    }

    #[test]
    fn english_keys() {
        assert_eq!(t(Language::En, "tray.quit"), "Quit");
        assert_eq!(t(Language::En, "tray.toggle_spanning"), "Toggle spanning");
    }

    #[test]
    fn tooltip_is_luna() {
        assert_eq!(t(Language::Th, "tray.tooltip"), "LUNA");
        assert_eq!(t(Language::En, "tray.tooltip"), "LUNA");
    }

    #[test]
    fn unknown_key_returns_key() {
        assert_eq!(t(Language::En, "nope"), "nope");
    }
}


