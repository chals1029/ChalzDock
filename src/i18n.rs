use crate::config::LanguagePref;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const EN_JSON: &str = include_str!("../assets/i18n/en.json");
const ZH_CN_JSON: &str = include_str!("../assets/i18n/zh-CN.json");

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Locale {
    En = 0,
    ZhCn = 1,
}

impl Locale {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ZhCn,
            _ => Self::En,
        }
    }
}

static ACTIVE_LOCALE: AtomicU8 = AtomicU8::new(Locale::En as u8);
static EN_CATALOG: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
static ZH_CN_CATALOG: OnceLock<HashMap<String, &'static str>> = OnceLock::new();

fn parse_catalog(raw: &str) -> HashMap<String, &'static str> {
    let parsed: HashMap<String, String> = serde_json::from_str(raw).unwrap_or_default();
    parsed
        .into_iter()
        .map(|(k, v)| {
            let leaked: &'static str = Box::leak(v.into_boxed_str());
            (k, leaked)
        })
        .collect()
}

fn catalog_for(locale: Locale) -> &'static HashMap<String, &'static str> {
    match locale {
        Locale::En => EN_CATALOG.get_or_init(|| parse_catalog(EN_JSON)),
        Locale::ZhCn => ZH_CN_CATALOG.get_or_init(|| parse_catalog(ZH_CN_JSON)),
    }
}

/// Pure helper mapping a Win32 LANGID (from `GetUserDefaultUILanguage`) to a supported `Locale`.
/// Simplified Chinese (`zh-Hans` 0x0004, `zh-CN` 0x0804, `zh-SG` 0x1004) maps to `Locale::ZhCn`;
/// all other languages (including `zh-TW` 0x0404 and `en-US` 0x0409) map to `Locale::En`.
pub fn locale_from_win32_langid(lang_id: u16) -> Locale {
    let primary = lang_id & 0x03FF;
    let sublang = (lang_id >> 10) & 0x3F;
    if primary == 0x04 && matches!(sublang, 0x00 | 0x02 | 0x04) {
        Locale::ZhCn
    } else {
        Locale::En
    }
}

pub fn detect_os_locale() -> Locale {
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    locale_from_win32_langid(lang_id)
}

pub fn resolve_locale(pref: LanguagePref) -> Locale {
    match pref {
        LanguagePref::Auto => detect_os_locale(),
        LanguagePref::En => Locale::En,
        LanguagePref::ZhCn => Locale::ZhCn,
    }
}

pub fn set_language(pref: LanguagePref) -> Locale {
    let resolved = resolve_locale(pref);
    set_locale(resolved);
    resolved
}

pub fn set_locale(locale: Locale) {
    ACTIVE_LOCALE.store(locale as u8, Ordering::Release);
}

pub fn current_locale() -> Locale {
    Locale::from_u8(ACTIVE_LOCALE.load(Ordering::Acquire))
}

pub fn tr(key: &str) -> &str {
    tr_for(current_locale(), key)
}

pub fn tr_for(locale: Locale, key: &str) -> &str {
    if let Some(&val) = catalog_for(locale).get(key) {
        return val;
    }
    if locale != Locale::En {
        if let Some(&val) = catalog_for(Locale::En).get(key) {
            return val;
        }
    }
    key
}

/// Single-pass named placeholder formatting (`{name}` -> value).
/// Argument values containing `{other}` are never re-scanned or double-substituted.
pub fn format_template(template: &str, args: &[(&str, &str)]) -> String {
    if args.is_empty() || !template.contains('{') {
        return template.to_string();
    }
    let bytes = template.as_bytes();
    let mut out = String::with_capacity(template.len() + 16);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let mut j = i + 1;
            let mut valid = false;
            while j < bytes.len() {
                if bytes[j] == b'}' {
                    valid = j > i + 1;
                    break;
                }
                if bytes[j] == b'{' {
                    break;
                }
                j += 1;
            }
            if valid {
                let name = &template[i + 1..j];
                if let Some(&(_, replacement)) = args.iter().find(|(k, _)| *k == name) {
                    out.push_str(replacement);
                    i = j + 1;
                    continue;
                }
            }
        }
        let ch = template[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn tr_fmt(key: &str, args: &[(&str, &str)]) -> String {
    tr_fmt_for(current_locale(), key, args)
}

pub fn tr_fmt_for(locale: Locale, key: &str, args: &[(&str, &str)]) -> String {
    format_template(tr_for(locale, key), args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn extract_placeholders(text: &str) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{' {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] != b'}' && bytes[j] != b'{' {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'}' && j > i + 1 {
                    set.insert(text[i + 1..j].to_string());
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
        set
    }

    #[test]
    fn catalogs_have_exact_key_parity_and_non_empty_values() {
        let en: HashMap<String, String> =
            serde_json::from_str(EN_JSON).expect("assets/i18n/en.json must be valid JSON");
        let zh: HashMap<String, String> =
            serde_json::from_str(ZH_CN_JSON).expect("assets/i18n/zh-CN.json must be valid JSON");

        assert!(!en.is_empty(), "en.json must not be empty");
        assert!(!zh.is_empty(), "zh-CN.json must not be empty");

        let en_keys: BTreeSet<&str> = en.keys().map(String::as_str).collect();
        let zh_keys: BTreeSet<&str> = zh.keys().map(String::as_str).collect();

        let missing_in_zh: Vec<&str> = en_keys.difference(&zh_keys).copied().collect();
        let extra_in_zh: Vec<&str> = zh_keys.difference(&en_keys).copied().collect();
        assert!(
            missing_in_zh.is_empty(),
            "keys missing in zh-CN.json: {missing_in_zh:?}"
        );
        assert!(
            extra_in_zh.is_empty(),
            "extra keys in zh-CN.json: {extra_in_zh:?}"
        );

        for (k, v) in &en {
            assert!(!v.trim().is_empty(), "en.json key '{k}' has empty value");
        }
        for (k, v) in &zh {
            assert!(!v.trim().is_empty(), "zh-CN.json key '{k}' has empty value");
        }
    }

    #[test]
    fn catalogs_have_exact_placeholder_parity() {
        let en: HashMap<String, String> = serde_json::from_str(EN_JSON).unwrap();
        let zh: HashMap<String, String> = serde_json::from_str(ZH_CN_JSON).unwrap();

        for (key, en_val) in &en {
            let zh_val = zh.get(key).expect("missing zh-CN key");
            let en_ph = extract_placeholders(en_val);
            let zh_ph = extract_placeholders(zh_val);
            assert_eq!(
                en_ph, zh_ph,
                "placeholder mismatch for key '{key}': en={en_ph:?}, zh={zh_ph:?}"
            );
        }
    }

    #[test]
    fn locale_from_win32_langid_maps_simplified_chinese_and_defaults_others_to_en() {
        // Simplified Chinese variants -> ZhCn
        assert_eq!(locale_from_win32_langid(0x0804), Locale::ZhCn); // zh-CN
        assert_eq!(locale_from_win32_langid(0x1004), Locale::ZhCn); // zh-SG
        assert_eq!(locale_from_win32_langid(0x0004), Locale::ZhCn); // zh-Hans

        // Traditional Chinese & non-Chinese -> En
        assert_eq!(locale_from_win32_langid(0x0404), Locale::En); // zh-TW
        assert_eq!(locale_from_win32_langid(0x0C04), Locale::En); // zh-HK
        assert_eq!(locale_from_win32_langid(0x1404), Locale::En); // zh-MO
        assert_eq!(locale_from_win32_langid(0x0409), Locale::En); // en-US
        assert_eq!(locale_from_win32_langid(0x0411), Locale::En); // ja-JP
        assert_eq!(locale_from_win32_langid(0x0000), Locale::En); // neutral
    }

    #[test]
    fn tr_fmt_supports_reordering_and_prevents_double_substitution() {
        let reordered = format_template(
            "In {place}, {name} has {count} items ({name})",
            &[("name", "Chalz"), ("count", "3"), ("place", "Dock")],
        );
        assert_eq!(reordered, "In Dock, Chalz has 3 items (Chalz)");

        // Value containing another placeholder name must NOT be substituted again
        let no_double = format_template(
            "{a} -> {b}",
            &[("a", "{b}"), ("b", "SAFE")],
        );
        assert_eq!(no_double, "{b} -> SAFE");

        // Unknown placeholders and unclosed braces stay intact without panicking
        let literal = format_template("Keep {unknown} and {unclosed", &[("a", "1")]);
        assert_eq!(literal, "Keep {unknown} and {unclosed");
    }

    #[test]
    fn fallback_returns_key_for_missing_entries_and_resolves_zh_cn() {
        assert_eq!(tr_for(Locale::En, "missing.key.xyz"), "missing.key.xyz");
        assert_eq!(tr_for(Locale::ZhCn, "missing.key.xyz"), "missing.key.xyz");
        assert_eq!(resolve_locale(LanguagePref::En), Locale::En);
        assert_eq!(resolve_locale(LanguagePref::ZhCn), Locale::ZhCn);
        assert_eq!(current_locale(), Locale::En);
        assert_ne!(
            tr_for(Locale::En, "settings.tab.general"),
            tr_for(Locale::ZhCn, "settings.tab.general")
        );
    }

    fn collect_rs_sources(dir: &std::path::Path, buf: &mut String) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_sources(&path, buf);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    buf.push_str(&content);
                    buf.push('\n');
                }
            }
        }
    }

    #[test]
    fn all_catalog_keys_are_referenced_in_src() {
        let en: HashMap<String, String> = serde_json::from_str(EN_JSON).unwrap();
        let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut all_src = String::new();
        collect_rs_sources(&src_dir, &mut all_src);
        let mut unused: Vec<&str> = en
            .keys()
            .map(String::as_str)
            .filter(|k| !all_src.contains(&format!("\"{k}\"")))
            .collect();
        unused.sort_unstable();
        assert!(
            unused.is_empty(),
            "unused i18n keys found ({}): {unused:?}",
            unused.len()
        );
    }
}
