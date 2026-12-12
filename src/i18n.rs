//! Embedded UI labels: one row per language, one column per command.
use std::collections::HashMap;

pub const LABELS: &str = include_str!("../assets/labels.txt");

#[derive(Clone)]
pub struct Locale {
    code: String,
    map: HashMap<&'static str, &'static str>,
}

impl Locale {
    pub fn load(code: &str) -> Option<Locale> {
        let code = language(code)?;
        let mut lines = LABELS.lines();
        let keys = lines.next()?.split('|').skip(1);
        let row = lines.find(|row| row.split_once('|').is_some_and(|(tag, _)| tag == code))?;
        let map = keys
            .zip(row.split('|').skip(1))
            .filter(|(_, s)| !s.is_empty())
            .collect();
        Some(Locale {
            code: code.to_owned(),
            map,
        })
    }

    pub fn available() -> Vec<&'static str> {
        LABELS
            .lines()
            .skip(1)
            .filter_map(|row| row.split_once('|').map(|(tag, _)| tag))
            .collect()
    }

    /// Translate a key; falls back to English, then to the key itself.
    pub fn t(&self, key: &str) -> String {
        if let Some(v) = self.map.get(key) {
            return (*v).to_owned();
        }
        static EN: std::sync::OnceLock<Locale> = std::sync::OnceLock::new();
        if self.code != "en" {
            let en = EN.get_or_init(|| Locale::load("en").expect("embedded en"));
            if let Some(v) = en.map.get(key) {
                return (*v).to_owned();
            }
        }
        key.to_string()
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn tr<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.code() == "ru" {
            ru
        } else {
            en
        }
    }
}
fn language(value: &str) -> Option<&'static str> {
    let code = value.split(['.', '@']).next()?.replace('_', "-");
    let base = code.split('-').next()?;
    let codes = Locale::available();
    codes
        .iter()
        .copied()
        .find(|s| s.eq_ignore_ascii_case(&code))
        .or_else(|| codes.iter().copied().find(|s| s.eq_ignore_ascii_case(base)))
        .or_else(|| {
            codes.into_iter().find(|s| {
                s.split('-')
                    .next()
                    .is_some_and(|c| c.eq_ignore_ascii_case(base))
            })
        })
}
pub fn system_locale_code() -> String {
    #[cfg(windows)]
    {
        let mut buf = [0u16; 85];
        let n = unsafe {
            windows_sys::Win32::Globalization::GetUserDefaultLocaleName(
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        if n > 1 {
            return language(&String::from_utf16_lossy(&buf[..n as usize - 1]))
                .unwrap_or("en")
                .to_owned();
        }
    }
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(tag) = std::env::var(key) {
            if !tag.is_empty() {
                return language(&tag).unwrap_or("en").to_owned();
            }
        }
    }
    "en".into()
}

#[test]
fn labels_have_unique_keys_and_complete_rows() {
    use std::collections::HashSet;
    let mut lines = LABELS.lines();
    let header: Vec<_> = lines.next().unwrap().split('|').collect();
    assert_eq!(header.len(), header.iter().collect::<HashSet<_>>().len());
    let mut codes = HashSet::new();
    for row in lines {
        let cells: Vec<_> = row.split('|').collect();
        assert_eq!(cells.len(), header.len(), "{}", cells[0]);
        assert!(cells.iter().all(|s| !s.trim().is_empty()));
        assert!(codes.insert(cells[0].to_ascii_lowercase()));
    }
    assert!(codes.contains("en") && codes.contains("ru"));
}
