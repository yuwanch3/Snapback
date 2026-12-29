//! Tiny menu localization layer. Only menu chrome is translated; snapshot
//! data, labels, diffs and daemon messages are shown verbatim.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Id,
    En,
}

impl Default for Lang {
    fn default() -> Self {
        default_lang()
    }
}

pub fn default_lang() -> Lang {
    Lang::from_locale(sys_locale::get_locale())
}

impl Lang {
    pub fn label(self) -> &'static str {
        match self {
            Lang::Id => "Bahasa Indonesia",
            Lang::En => "English",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Lang::Id => Lang::En,
            Lang::En => Lang::Id,
        }
    }

    pub fn from_locale(locale: Option<String>) -> Self {
        match locale {
            Some(value) => {
                let lower = value.to_ascii_lowercase();
                if lower.starts_with("en") {
                    Lang::En
                } else {
                    Lang::Id
                }
            }
            None => Lang::Id,
        }
    }
}

/// Pick the Indonesian or English string.
pub fn tr(lang: Lang, id: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Id => id,
        Lang::En => en,
    }
}

/// Pick between two owned strings.
pub fn trs(lang: Lang, id: impl Into<String>, en: impl Into<String>) -> String {
    match lang {
        Lang::Id => id.into(),
        Lang::En => en.into(),
    }
}

/// Join key hints with the `·` separator used by the mockups.
pub fn hints(lang: Lang, parts: &[(&'static str, &'static str)]) -> String {
    parts
        .iter()
        .map(|(id, en)| tr(lang, id, en))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Human relative time in the menu language (e.g. `2 mnt lalu` / `2 min ago`).
pub fn relative_time(lang: Lang, ts_ms: i64, now_ms: i64) -> String {
    let mut diff = now_ms.saturating_sub(ts_ms);
    if diff < 0 {
        diff = 0;
    }
    let secs = diff / 1000;
    if secs < 60 {
        return tr(lang, "baru saja", "just now").to_string();
    }
    let mins = secs / 60;
    if mins < 60 {
        return match lang {
            Lang::Id => format!("{mins} mnt lalu"),
            Lang::En => format!("{mins} min ago"),
        };
    }
    let hours = mins / 60;
    if hours < 24 {
        return match lang {
            Lang::Id => format!("{hours} jam lalu"),
            Lang::En => format!("{hours} h ago"),
        };
    }
    let days = hours / 24;
    if days == 1 {
        return tr(lang, "kemarin", "yesterday").to_string();
    }
    if days < 30 {
        return match lang {
            Lang::Id => format!("{days} hari lalu"),
            Lang::En => format!("{days} d ago"),
        };
    }
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ts_ms)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_else(|| format!("ts={ts_ms}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_mapping_defaults_to_indonesian() {
        assert_eq!(Lang::from_locale(Some("id-ID".into())), Lang::Id);
        assert_eq!(Lang::from_locale(Some("en-US".into())), Lang::En);
        assert_eq!(Lang::from_locale(Some("fr-FR".into())), Lang::Id);
        assert_eq!(Lang::from_locale(None), Lang::Id);
    }

    #[test]
    fn relative_time_is_readable() {
        let now = 1_000_000_000i64;
        assert_eq!(relative_time(Lang::Id, now - 5_000, now), "baru saja");
        assert_eq!(relative_time(Lang::Id, now - 120_000, now), "2 mnt lalu");
        assert_eq!(relative_time(Lang::En, now - 120_000, now), "2 min ago");
        assert_eq!(relative_time(Lang::En, now - 3_600_000, now), "1 h ago");
        assert_eq!(
            relative_time(Lang::En, now - 26 * 3_600_000, now),
            "yesterday"
        );
        assert_eq!(
            relative_time(Lang::Id, now - 3 * 86_400_000, now),
            "3 hari lalu"
        );
    }
}
