use chrono::{DateTime, Local, Utc};

#[cfg(feature = "capture-clock")]
pub fn now_utc() -> DateTime<Utc> {
    use std::sync::OnceLock;
    static FIXED: OnceLock<DateTime<Utc>> = OnceLock::new();
    *FIXED.get_or_init(|| {
        let raw = std::env::var("ACTA_CAPTURE_NOW")
            .unwrap_or_else(|_| "2026-12-26T00:30:00Z".to_string());
        let fixed = DateTime::parse_from_rfc3339(&raw)
            .unwrap_or_else(|error| panic!("ACTA_CAPTURE_NOW={raw:?}: {error}"))
            .with_timezone(&Utc);
        eprintln!("rune: capture-clock {}", fixed.to_rfc3339());
        fixed
    })
}

#[cfg(not(feature = "capture-clock"))]
pub fn now_utc() -> DateTime<Utc> {
    Utc::now()
}

#[cfg(feature = "capture-clock")]
pub fn now_local() -> DateTime<Local> {
    now_utc().with_timezone(&Local)
}

#[cfg(not(feature = "capture-clock"))]
pub fn now_local() -> DateTime<Local> {
    Local::now()
}

pub fn init_capture_clock() {
    #[cfg(feature = "capture-clock")]
    {
        let _ = now_utc();
    }
}
