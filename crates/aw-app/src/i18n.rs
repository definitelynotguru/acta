//! ActivityWatch web UI locale catalogs and locale-selection helpers.
//!
//! The JSON catalogs are generated verbatim from upstream
//! `aw-webui/src/i18n/locales/*.ts` and flattened to dotted keys. Lookups use
//! upstream's English fallback semantics; interpolation remains the caller's
//! responsibility because Vue's `{name}` placeholders are message data rather
//! than a separate catalog format.

use std::collections::HashMap;
use std::sync::OnceLock;

pub const SUPPORTED_LOCALES: &[(&str, &str)] = &[
    ("ar", "العربية"),
    ("bn", "বাংলা"),
    ("de", "Deutsch"),
    ("en", "English"),
    ("es", "Español"),
    ("fr", "Français"),
    ("hi", "हिन्दी"),
    ("id", "Bahasa Indonesia"),
    ("ja", "日本語"),
    ("pt-BR", "Português (Brasil)"),
    ("ru", "Русский"),
    ("sv", "Svenska"),
    ("sw", "Kiswahili"),
    ("uk", "Українська"),
    ("ur", "اردو"),
    ("zh-CN", "简体中文"),
];

pub fn is_supported_locale(locale: &str) -> bool {
    SUPPORTED_LOCALES.iter().any(|(id, _)| *id == locale)
}

pub fn language_name(locale: &str) -> &'static str {
    SUPPORTED_LOCALES
        .iter()
        .find(|(id, _)| *id == locale)
        .map(|(_, name)| *name)
        .unwrap_or("English")
}

pub fn is_rtl_locale(locale: &str) -> bool {
    matches!(locale, "ar" | "ur")
}

fn normalize_system_language(language: &str) -> Option<&'static str> {
    let language = language.trim().replace('_', "-").to_lowercase();
    let supported = [
        ("ar", "ar"),
        ("bn", "bn"),
        ("de", "de"),
        ("en", "en"),
        ("es", "es"),
        ("fr", "fr"),
        ("hi", "hi"),
        ("id", "id"),
        ("ja", "ja"),
        ("pt", "pt-BR"),
        ("ru", "ru"),
        ("sv", "sv"),
        ("sw", "sw"),
        ("uk", "uk"),
        ("ur", "ur"),
        ("zh", "zh-CN"),
    ];
    if language == "in" || language.starts_with("in-") {
        return Some("id");
    }
    supported
        .iter()
        .find(|(prefix, _)| language.starts_with(prefix))
        .map(|(_, locale)| *locale)
}

/// Native analogue of upstream `detectBrowserLocale`. Rune exposes the OS's
/// preferred-language list; use the first supported entry and English as the
/// same ultimate fallback as the browser UI.
pub fn detect_system_locale() -> &'static str {
    rune::system_languages()
        .iter()
        .find_map(|language| normalize_system_language(language))
        .unwrap_or("en")
}

fn parse_catalog(
    locale: &'static str,
    json: &'static str,
) -> (&'static str, HashMap<String, String>) {
    let catalog = serde_json::from_str(json).unwrap_or_else(|err| {
        panic!("invalid embedded ActivityWatch locale catalog {locale}: {err}")
    });
    (locale, catalog)
}

fn catalogs() -> &'static HashMap<&'static str, HashMap<String, String>> {
    static CATALOGS: OnceLock<HashMap<&'static str, HashMap<String, String>>> = OnceLock::new();
    CATALOGS.get_or_init(|| {
        HashMap::from([
            parse_catalog("ar", include_str!("../assets/i18n/ar.json")),
            parse_catalog("bn", include_str!("../assets/i18n/bn.json")),
            parse_catalog("de", include_str!("../assets/i18n/de.json")),
            parse_catalog("en", include_str!("../assets/i18n/en.json")),
            parse_catalog("es", include_str!("../assets/i18n/es.json")),
            parse_catalog("fr", include_str!("../assets/i18n/fr.json")),
            parse_catalog("hi", include_str!("../assets/i18n/hi.json")),
            parse_catalog("id", include_str!("../assets/i18n/id.json")),
            parse_catalog("ja", include_str!("../assets/i18n/ja.json")),
            parse_catalog("pt-BR", include_str!("../assets/i18n/pt-BR.json")),
            parse_catalog("ru", include_str!("../assets/i18n/ru.json")),
            parse_catalog("sv", include_str!("../assets/i18n/sv.json")),
            parse_catalog("sw", include_str!("../assets/i18n/sw.json")),
            parse_catalog("uk", include_str!("../assets/i18n/uk.json")),
            parse_catalog("ur", include_str!("../assets/i18n/ur.json")),
            parse_catalog("zh-CN", include_str!("../assets/i18n/zh-CN.json")),
        ])
    })
}

/// Look up a flattened upstream Vue i18n key. Unknown locales and missing
/// translations fall back to English; unknown keys return the key itself so
/// incomplete porting is visible during development rather than blank.
pub fn tr(locale: &str, key: &'static str) -> &'static str {
    let catalogs = catalogs();
    let locale = if is_supported_locale(locale) {
        locale
    } else {
        "en"
    };
    catalogs
        .get(locale)
        .and_then(|catalog| catalog.get(key))
        .or_else(|| catalogs.get("en").and_then(|catalog| catalog.get(key)))
        .map(String::as_str)
        .unwrap_or(key)
}

/// Replace Vue-style `{name}` interpolation fields in message order-neutral
/// fashion. Missing fields intentionally remain braced, matching Vue's visible
/// incomplete-interpolation behavior closely enough for diagnostics.
pub fn interpolate(message: &str, fields: &[(&str, &str)]) -> String {
    let mut out = message.to_string();
    for (name, value) in fields {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_upstream_locales_are_supported_with_endonyms() {
        assert_eq!(SUPPORTED_LOCALES.len(), 16);
        assert!(is_supported_locale("zh-CN"));
        assert_eq!(language_name("pt-BR"), "Português (Brasil)");
        assert!(!is_supported_locale("pt"));
    }

    #[test]
    fn upstream_system_locale_prefixes_match_supported_locales() {
        assert_eq!(normalize_system_language("es-ES"), Some("es"));
        assert_eq!(normalize_system_language("in-ID"), Some("id"));
        assert_eq!(normalize_system_language("pt-PT"), Some("pt-BR"));
        assert_eq!(normalize_system_language("zh-Hant-TW"), Some("zh-CN"));
        assert_eq!(normalize_system_language("nl-NL"), None);
    }

    #[test]
    fn catalog_lookup_uses_english_fallback_and_rtl_matches_upstream() {
        assert_eq!(tr("es", "nav.timeline"), "Línea de tiempo");
        assert_eq!(tr("zz", "nav.timeline"), "Timeline");
        assert!(is_rtl_locale("ar"));
        assert!(is_rtl_locale("ur"));
        assert!(!is_rtl_locale("he"));
    }

    #[test]
    fn vue_placeholders_interpolate_by_name() {
        assert_eq!(
            interpolate("Hello {name}", &[("name", "Acta")]),
            "Hello Acta"
        );
    }
}
