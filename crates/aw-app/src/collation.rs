use std::cmp::Ordering;
use std::sync::OnceLock;

use icu_collator::{CollatorBorrowed, options::CollatorOptions};
use icu_locale::locale;

fn collator() -> Option<&'static CollatorBorrowed<'static>> {
    static COLLATOR: OnceLock<Option<CollatorBorrowed<'static>>> = OnceLock::new();
    COLLATOR
        .get_or_init(|| {
            // JavaScript's argument-free `localeCompare` uses the runtime's
            // Unicode collation rather than byte ordering. The root collator is
            // the deterministic part common to browser locales; browser-specific
            // tailorings only matter for a small set of localized letters.
            CollatorBorrowed::try_new(locale!("und").into(), CollatorOptions::default()).ok()
        })
        .as_ref()
}

/// Compare strings with Unicode collation, matching the useful behavior of
/// upstream JavaScript's argument-free `localeCompare` rather than Rust byte
/// ordering. Fall back to byte ordering only if ICU's baked data is unavailable.
pub(crate) fn upstream_locale_compare(a: &str, b: &str) -> Ordering {
    collator().map_or_else(|| a.cmp(b), |collator| collator.compare(a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_collation_matches_browser_observed_examples() {
        assert_eq!(upstream_locale_compare("a", "A"), Ordering::Less);
        assert_eq!(upstream_locale_compare("az", "æ"), Ordering::Greater);
        assert_eq!(upstream_locale_compare("æ", "ae"), Ordering::Greater);
        assert_eq!(upstream_locale_compare("ß", "ss"), Ordering::Greater);
        assert_eq!(upstream_locale_compare("_a", "-a"), Ordering::Less);
        assert_eq!(upstream_locale_compare("-a", "0a"), Ordering::Less);
        assert_eq!(upstream_locale_compare("0a", "Aa"), Ordering::Less);
        assert_eq!(upstream_locale_compare("Aa", "aa"), Ordering::Greater);
    }
}
