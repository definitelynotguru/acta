use std::sync::OnceLock;

use crate::theme::awtype as type_;
use rune::{
    Cursor, Cx, El, Icon, Pixels, ScrollSpec, Tx, col, el, hairline, icon, row, spacer, text,
};
use rune_kit::{Kit, Menu, MenuItem, Placement};

use crate::routes::{Route, SettingsGroup};
use crate::theme::AwTheme;
use crate::{AppState, activity_route};

static CALENDAR_DAY: Icon = Icon::svg(
    "calendar-day",
    r#"<svg viewBox="0 0 448 512"><path d="M0 464v-272h448v272c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48zM64 272v96c0 8.8 7.2 16 16 16h96c8.8 0 16-7.2 16-16v-96c0-8.8-7.2-16-16-16h-96c-8.8 0-16 7.2-16 16zM400 64c26.5 0 48 21.5 48 48v48h-448v-48c0-26.5 21.5-48 48-48h48v-48c0-8.8 7.2-16 16-16h32c8.8 0 16 7.2 16 16v48h128v-48c0-8.8 7.2-16 16-16h32c8.8 0 16 7.2 16 16v48h48z" fill="currentColor"/></svg>"#,
);
static STREAM: Icon = Icon::svg(
    "stream",
    r#"<svg viewBox="0 0 512 512"><path d="M16 128c-8.8 0-16-7.2-16-16v-64c0-8.8 7.2-16 16-16h416c8.8 0 16 7.2 16 16v64c0 8.8-7.2 16-16 16h-416zM496 208c8.8 0 16 7.2 16 16v64c0 8.8-7.2 16-16 16h-416c-8.8 0-16-7.2-16-16v-64c0-8.8 7.2-16 16-16h416zM432 384c8.8 0 16 7.2 16 16v64c0 8.8-7.2 16-16 16h-416c-8.8 0-16-7.2-16-16v-64c0-8.8 7.2-16 16-16h416z" fill="currentColor"/></svg>"#,
);
static STOPWATCH: Icon = Icon::svg(
    "stopwatch",
    r#"<svg viewBox="0 0 448 512"><path d="M432 304c0 114.9-93.1 208-208 208s-208-93.1-208-208c0-104 76.3-190.2 176-205.5v-34.5h-28c-6.6 0-12-5.4-12-12v-40c0-6.6 5.4-12 12-12h120c6.6 0 12 5.4 12 12v40c0 6.6-5.4 12-12 12h-28v34.5c37.5 5.8 71.7 21.6 99.7 44.6l27.5-27.5c4.7-4.7 12.3-4.7 17 0l28.3 28.3c4.7 4.7 4.7 12.3 0 17l-29.4 29.4-0.6 0.6c21.2 32.4 33.5 71.3 33.5 113.1zM256 340v-151.5c0-6.6-5.4-12-12-12h-40c-6.6 0-12 5.4-12 12v151.5c0 6.6 5.4 12 12 12h40c6.6 0 12-5.4 12-12z" fill="currentColor"/></svg>"#,
);
static TOOLS: Icon = Icon::svg(
    "tools",
    r#"<svg viewBox="0 0 512 512"><path d="M501.1 395.7c14.5 14.5 14.5 38.1 0 52.7l-52.7 52.7c-14.5 14.6-38.1 14.6-52.7 0l-117.1-117.1c-23.1-23.1-27.5-57.6-13.9-85.4l-106.6-106.6h-62.1l-96-128 64-64 128 96v62.1l106.6 106.6c27.8-13.7 62.3-9.2 85.4 13.9zM331.7 225c-8.2 0-16.6 1-24.7 2.9l-82.1-82.1c-0.7-37.5 12.7-75.1 41.2-103.6 37-37 89.2-49.6 136.6-37.9 9.1 2.3 12.3 13.6 5.7 20.2l-74.4 74.4 11.3 67.9 67.9 11.3 74.4-74.4c6.6-6.6 17.9-3.5 20.1 5.5 11.8 47.4-0.8 99.6-37.9 136.7-13 13-28 22.6-43.8 29.5l-19.4-19.4c-20-20-46.6-31-74.9-31zM227.8 307c-4.9 21.1-2.6 42.8 5 62.7l-123.6 123.6c-25 25-65.5 25-90.5 0s-25-65.5 0-90.5l152.4-152.5zM64 472c13.3 0 24-10.8 24-24 0-13.3-10.7-24-24-24s-24 10.7-24 24c0 13.2 10.8 24 24 24z" fill="currentColor"/></svg>"#,
);
static DATABASE: Icon = Icon::svg(
    "database",
    r#"<svg viewBox="0 0 448 512"><path d="M448 73.1v45.7c0 40.3-100.3 73.1-224 73.1s-224-32.9-224-73.1v-45.7c0-40.3 100.3-73.1 224-73.1s224 32.9 224 73.1zM448 176v102.9c0 40.3-100.3 73.1-224 73.1s-224-32.9-224-73.1v-102.9c48.1 33.1 136.2 48.6 224 48.6s175.9-15.4 224-48.6zM448 336v102.9c0 40.3-100.3 73.1-224 73.1s-224-32.9-224-73.1v-102.9c48.1 33.1 136.2 48.6 224 48.6s175.9-15.4 224-48.6z" fill="currentColor"/></svg>"#,
);
static COG: Icon = Icon::svg(
    "cog",
    r#"<svg viewBox="0 0 512 512"><path d="M487.4 315.7c4.9 2.8 7.1 8.6 5.6 14.1-11.1 35.7-30 67.9-54.7 94.6-3.8 4.2-9.9 5.1-14.8 2.3l-42.6-24.6c-18 15.3-38.6 27.2-60.8 35.1v49.2c0 5.6-3.9 10.5-9.4 11.7-34.9 7.8-72.5 8.2-109.2 0-5.5-1.2-9.4-6.1-9.4-11.7v-49.2c-22.3-7.8-42.9-19.7-60.8-35.1l-42.6 24.6c-4.8 2.8-11 1.8-14.8-2.3-24.7-26.8-43.6-59-54.7-94.6-1.6-5.4 0.6-11.2 5.5-14l42.6-24.6c-4.3-23.2-4.3-47 0-70.2l-42.6-24.6c-4.9-2.8-7.2-8.6-5.5-14 11.1-35.7 30-67.9 54.7-94.6 3.8-4.2 9.9-5.1 14.8-2.3l42.5 24.6c18-15.3 38.6-27.2 60.8-35.1v-49.2c0-5.6 3.9-10.5 9.4-11.7 34.9-7.8 72.5-8.2 109.2 0 5.5 1.2 9.4 6.1 9.4 11.7v49.1c22.3 7.8 42.9 19.7 60.8 35.1l42.6-24.6c4.8-2.8 11-1.8 14.8 2.3 24.7 26.8 43.6 59 54.7 94.6 1.6 5.4-0.6 11.2-5.5 14l-42.6 24.6c4.3 23.2 4.3 47 0 70.2zM256 336c44.1 0 80-35.9 80-80s-35.9-80-80-80-80 35.9-80 80 35.9 80 80 80z" fill="currentColor"/></svg>"#,
);
static HEART: Icon = Icon::svg(
    "heart",
    r#"<svg viewBox="0 0 512 512"><path d="M462.3 62.6c62.8 53.6 66.1 149.8 9.8 207.9l-193.5 199.8c-12.5 12.9-32.8 12.9-45.3 0l-193.5-199.8c-56.2-58.1-52.9-154.3 9.9-207.9 54.8-46.7 136.4-38.3 186.6 13.6l19.7 20.3 19.7-20.3c50.3-51.9 131.8-60.3 186.6-13.6z" fill="currentColor"/></svg>"#,
);
static BUG: Icon = Icon::svg(
    "bug",
    r#"<svg viewBox="0 0 512 512"><path d="M512 288.9c-0.5 17.4-15.2 31.1-32.7 31.1h-55.3v16c0 21.9-4.9 42.6-13.6 61.1l60.2 60.2c12.5 12.5 12.5 32.8 0 45.3-12.5 12.5-32.8 12.5-45.3 0l-54.7-54.7c-24.8 20.1-56.3 32.1-90.6 32.1v-244c0-6.6-5.4-12-12-12h-24c-6.6 0-12 5.4-12 12v244c-34.4 0-65.9-12-90.6-32.1l-54.7 54.7c-12.5 12.5-32.8 12.5-45.3 0-12.5-12.5-12.5-32.8 0-45.3l60.2-60.2c-8.7-18.6-13.6-39.3-13.6-61.1v-16h-55.3c-17.4 0-32.2-13.7-32.7-31.1-0.5-18.1 14-32.9 32-32.9h56v-58.7l-46.6-46.6c-12.5-12.5-12.5-32.8 0-45.3 12.5-12.5 32.8-12.5 45.3 0l54.6 54.6h229.5l54.6-54.6c12.5-12.5 32.8-12.5 45.3 0 12.5 12.5 12.5 32.8 0 45.3l-46.6 46.6v58.7h56c18 0 32.5 14.8 32 32.9zM257 0c61.9 0 112 50.1 112 112h-224c0-61.9 50.1-112 112-112z" fill="currentColor"/></svg>"#,
);
static QUESTION_CIRCLE: Icon = Icon::svg(
    "question-circle",
    r#"<svg viewBox="0 0 512 512"><path d="M504 256c0 137-111 248-248 248s-248-111-248-248c0-136.9 111-248 248-248s248 111.1 248 248zM262.7 90c-54.5 0-89.3 23-116.5 63.8-3.5 5.3-2.4 12.4 2.7 16.3l34.7 26.3c5.2 3.9 12.6 3 16.7-2.1 17.9-22.7 30.1-35.8 57.3-35.8 20.4 0 45.7 13.1 45.7 33 0 15-12.4 22.7-32.5 34-23.5 13.2-54.7 29.6-54.7 70.7v4c0 6.6 5.4 12 12 12h56c6.6 0 12-5.4 12-12v-1.3c0-28.5 83.2-29.6 83.2-106.7 0-58-60.2-102-116.5-102zM256 338c-25.4 0-46 20.6-46 46 0 25.4 20.6 46 46 46s46-20.6 46-46c0-25.4-20.6-46-46-46z" fill="currentColor"/></svg>"#,
);
static VOTE_YEA: Icon = Icon::svg(
    "vote-yea",
    r#"<svg viewBox="0 0 640 512"><path d="M608 320c17.7 0 32 14.3 32 32v96c0 17.7-14.3 32-32 32h-576c-17.7 0-32-14.3-32-32v-96c0-17.7 14.3-32 32-32h64v64h-22.4c-5.3 0-9.6 3.6-9.6 8v16c0 4.4 4.3 8 9.6 8h492.8c5.3 0 9.6-3.6 9.6-8v-16c0-4.4-4.3-8-9.6-8h-22.4v-64h64zM512 384h-384v-319.7c0-17.8 14.5-32.3 32.4-32.3h319.3c17.8 0 32.3 14.4 32.3 32.3v319.7zM211.2 202c-4.2 4.2-4.3 11 0 15.2l74.1 74.7c4.2 4.3 11 4.3 15.2 0.1l128.3-127.2c4.3-4.2 4.3-11 0.1-15.2l-25.3-25.5c-4.2-4.3-11-4.3-15.2-0.1l-95.2 94.4-41.3-41.6c-4.2-4.3-11-4.3-15.2-0.1z" fill="currentColor"/></svg>"#,
);
static HAND_HOLDING_HEART: Icon = Icon::svg(
    "hand-holding-heart",
    r#"<svg viewBox="0 0 576 512"><path d="M275.3 250.5l-108.9-114.2c-31.6-33.2-29.7-88.2 5.6-118.8 30.8-26.7 76.7-21.9 104.9 7.8l11.1 11.6 11.2-11.7c28.2-29.6 74.1-34.4 104.9-7.7 35.4 30.6 37.2 85.6 5.6 118.8l-108.9 114.2c-7.1 7.4-18.5 7.4-25.5 0zM565.3 328.1c15.1 13.6 13.9 36.8-1.3 48.9l-151.2 121c-11.4 9.1-25.5 14-40 14h-356.8c-8.8 0-16-7.2-16-16v-96c0-8.8 7.2-16 16-16h55.4l46.5-37.7c21-17 47.1-26.3 74.1-26.3h160c19.5 0 34.9 17.4 31.6 37.4-2.6 15.7-17.4 26.6-33.3 26.6h-78.3c-8.8 0-16 7.2-16 16s7.2 16 16 16h118.3c14.6 0 28.7-4.9 40-14l92.4-73.9c12.4-10 30.8-10.7 42.6 0z" fill="currentColor"/></svg>"#,
);
// Bootstrap's dropdown caret is a CSS triangle, not Font Awesome's tall
// caret-down glyph: 0.3em border widths make a 9.6x4.8 triangle at 16px.
static CARET_DOWN: Icon = Icon::svg(
    "bootstrap-caret-down",
    r#"<svg viewBox="0 0 10 5"><path d="M0 0h10l-5 5z" fill="currentColor"/></svg>"#,
);
static BARS: Icon = Icon::svg(
    "bars",
    r#"<svg viewBox="0 0 448 512"><path d="M16 132h416c8.8 0 16-7.2 16-16v-40c0-8.8-7.2-16-16-16h-416c-8.8 0-16 7.2-16 16v40c0 8.8 7.2 16 16 16zM16 292h416c8.8 0 16-7.2 16-16v-40c0-8.8-7.2-16-16-16h-416c-8.8 0-16 7.2-16 16v40c0 8.8 7.2 16 16 16zM16 452h416c8.8 0 16-7.2 16-16v-40c0-8.8-7.2-16-16-16h-416c-8.8 0-16 7.2-16 16v40c0 8.8 7.2 16 16 16z" fill="currentColor"/></svg>"#,
);
static TWITTER: Icon = Icon::svg(
    "brands/twitter",
    r#"<svg viewBox="0 0 512 512"><path d="M459.4 151.7c0.3 4.5 0.3 9.1 0.3 13.6 0 138.7-105.6 298.6-298.6 298.6-59.5 0-114.7-17.2-161.1-47.1 8.4 1 16.6 1.3 25.3 1.3 49.1 0 94.2-16.6 130.3-44.8-46.1-1-84.8-31.2-98.1-72.8 6.5 1 13 1.6 19.8 1.6 9.4 0 18.8-1.3 27.6-3.6-48.1-9.7-84.1-52-84.1-103v-1.3c14 7.8 30.2 12.7 47.4 13.3-28.3-18.8-46.8-51-46.8-87.4 0-19.5 5.2-37.4 14.3-53 51.7 63.7 129.3 105.3 216.4 109.8-1.6-7.8-2.6-15.9-2.6-24 0-57.8 46.8-104.9 104.9-104.9 30.2 0 57.5 12.7 76.7 33.1 23.7-4.5 46.5-13.3 66.6-25.3-7.8 24.4-24.4 44.8-46.1 57.8 21.1-2.3 41.6-8.1 60.4-16.2-14.3 20.8-32.2 39.3-52.6 54.3z" fill="currentColor"/></svg>"#,
);
static GITHUB: Icon = Icon::svg(
    "brands/github",
    r#"<svg viewBox="0 0 496 512"><path d="M165.9 397.4c0 2-2.3 3.6-5.2 3.6-3.3 0.3-5.6-1.3-5.6-3.6 0-2 2.3-3.6 5.2-3.6 3-0.3 5.6 1.3 5.6 3.6zM134.8 392.9c0.7-2 3.6-3 6.2-2.3 3 0.9 4.9 3.2 4.3 5.2-0.6 2-3.6 3-6.2 2-3-0.6-5-2.9-4.3-4.9zM179 391.2c2.9-0.3 5.6 1 5.9 2.9 0.3 2-1.7 3.9-4.6 4.6-3 0.7-5.6-0.6-5.9-2.6-0.3-2.3 1.7-4.2 4.6-4.9zM244.8 8c138.7 0 251.2 105.3 251.2 244 0 110.9-67.8 205.8-167.8 239-12.7 2.3-17.3-5.6-17.3-12.1 0-8.2 0.3-49.9 0.3-83.6 0-23.5-7.8-38.5-17-46.4 55.9-6.3 114.8-14 114.8-110.5 0-27.4-9.8-41.2-25.8-58.9 2.6-6.5 11.1-33.2-2.6-67.9-20.9-6.6-69 27-69 27-20-5.6-41.5-8.5-62.8-8.5s-42.8 2.9-62.8 8.5c0 0-48.1-33.5-69-27-13.7 34.6-5.2 61.4-2.6 67.9-16 17.6-23.6 31.4-23.6 58.9 0 96.2 56.4 104.3 112.3 110.5-7.2 6.6-13.7 17.7-16 33.7-14.3 6.6-51 17.7-72.9-20.9-13.7-23.8-38.6-25.8-38.6-25.8-24.5-0.3-1.6 15.4-1.6 15.4 16.4 7.5 27.8 36.6 27.8 36.6 14.7 44.8 84.7 29.8 84.7 29.8 0 21 0.3 55.2 0.3 61.4 0 6.5-4.5 14.4-17.3 12.1-99.7-33.4-169.5-128.3-169.5-239.2 0-138.7 106.1-244 244.8-244zM97.2 352.9c1.3-1.3 3.6-0.6 5.2 1 1.7 1.9 2 4.2 0.7 5.2-1.3 1.3-3.6 0.6-5.2-1-1.7-1.9-2-4.2-0.7-5.2zM86.4 344.8c0.7-1 2.3-1.3 4.3-0.7 2 1 3 2.6 2.3 3.9-0.7 1.4-2.7 1.7-4.3 0.7-2-1-3-2.6-2.3-3.9zM118.8 380.4c1.3-1.6 4.3-1.3 6.5 1 2 1.9 2.6 4.9 1.3 6.2-1.3 1.6-4.2 1.3-6.5-1-2.3-1.9-2.9-4.9-1.3-6.2zM107.4 365.7c1.6-1.3 4.2-0.3 5.6 2 1.6 2.3 1.6 4.9 0 6.2-1.3 1-4 0-5.6-2.3-1.6-2.3-1.6-4.9 0-5.9z" fill="currentColor"/></svg>"#,
);
static REDDIT: Icon = Icon::svg(
    "brands/reddit",
    r#"<svg viewBox="0 0 512 512"><path d="M201.5 305.5c-13.8 0-24.9-11.1-24.9-24.6 0-13.8 11.1-24.9 24.9-24.9 13.6 0 24.6 11.1 24.6 24.9 0 13.6-11.1 24.6-24.6 24.6zM504 256c0 137-111 248-248 248s-248-111-248-248 111-248 248-248 248 111 248 248zM371.7 214.8c-9.4 0-17.7 3.9-23.8 10-22.4-15.5-52.6-25.5-86.1-26.6l17.4-78.3 55.4 12.5c0 13.6 11.1 24.6 24.6 24.6 13.8 0 24.9-11.3 24.9-24.9 0-13.6-11.1-24.9-24.9-24.9-9.7 0-18 5.8-22.1 13.8l-61.2-13.6c-3-0.8-6.1 1.4-6.9 4.4l-19.1 86.4c-33.2 1.4-63.1 11.3-85.5 26.8-6.1-6.4-14.7-10.2-24.1-10.2-34.9 0-46.3 46.9-14.4 62.8-1.1 5-1.7 10.2-1.7 15.5 0 52.6 59.2 95.2 132 95.2 73.1 0 132.3-42.6 132.3-95.2 0-5.3-0.6-10.8-1.9-15.8 31.3-16 19.8-62.5-14.9-62.5zM302.8 331c2.2-2.2 6.1-2.2 8.3 0 2.5 2.5 2.5 6.4 0 8.6-22.9 22.8-87.4 22.8-110.2 0-2.5-2.2-2.5-6.1 0-8.6 2.2-2.2 6.1-2.2 8.3 0 17.5 17.9 75.4 18.2 93.6 0zM310.5 256c13.9 0 24.9 11.1 24.9 24.9 0 13.5-11.1 24.6-24.9 24.6-13.5 0-24.6-11-24.6-24.6 0-13.8 11-24.9 24.6-24.9z" fill="currentColor"/></svg>"#,
);
const LOGO_RLE_BASE64: &str = concat!(
    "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",
);

fn decode_base64(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for byte in s.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b'\t' | b' ' => continue,
            _ => continue,
        } as u32;
        buf = (buf << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1u32 << bits) - 1;
        }
    }
    out
}

/// The real ActivityWatch mark, embedded because this ownership slice cannot add
/// an asset file. It is the verified 128x128 logo shipped by the upstream
/// ActivityWatch workspace (`awatcher/src/bundle/logo.png`), decoded through
/// Rune's image pipeline rather than approximated with a letter tile.
fn logo_pixels() -> &'static Pixels {
    static LOGO: OnceLock<Pixels> = OnceLock::new();
    LOGO.get_or_init(|| {
        // Run-length encoded RGBA at the source asset's 128x128 size: five
        // bytes per run (count, red, green, blue, alpha). This keeps the exact
        // upstream pixels but avoids a PNG decode and ICC conversion in every
        // first frame.
        let packed = decode_base64(LOGO_RLE_BASE64);
        let mut rgba = Vec::with_capacity(128 * 128 * 4);
        for run in packed.chunks_exact(5) {
            for _ in 0..run[0] {
                rgba.extend_from_slice(&run[1..5]);
            }
        }
        Pixels::from_rgba(128, 128, rgba)
    })
}

fn shell_locale(s: &AppState) -> String {
    let configured = crate::pages::settings::categories::effective_str(s, "locale", "");
    crate::resolve_locale(&configured, crate::i18n::detect_system_locale())
}

fn localized_shell_label(locale: &str, key: &'static str) -> &'static str {
    crate::i18n::tr(locale, key)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActivityNavView {
    name: String,
    host: String,
    android: bool,
}

/// Header device entries from upstream `Header.vue`: any bucket establishes
/// its host, Android wins when a currentwindow bucket id contains `android`,
/// and non-Android `unknown` is hidden. BTree ordering keeps the native menu
/// stable even though the server map itself is unordered.
fn activity_nav_views(
    buckets: &std::collections::HashMap<String, aw_models::Bucket>,
) -> Vec<ActivityNavView> {
    let mut types_by_host = std::collections::BTreeMap::<String, (bool, bool)>::new();
    for bucket in buckets.values() {
        let entry = types_by_host.entry(bucket.hostname.clone()).or_default();
        if bucket._type == "afkstatus" {
            entry.0 = true;
        }
        if bucket._type == "currentwindow" {
            entry.1 = true;
        }
    }
    types_by_host
        .into_iter()
        .filter_map(|(host, (_afk, window))| {
            let android = window
                && buckets.values().any(|bucket| {
                    bucket.hostname == host
                        && bucket._type == "currentwindow"
                        && bucket.id.contains("android")
                });
            if android {
                Some(ActivityNavView {
                    name: format!("{host} (Android)"),
                    host,
                    android: true,
                })
            } else if host != "unknown" {
                Some(ActivityNavView {
                    name: host.clone(),
                    host,
                    android: false,
                })
            } else {
                None
            }
        })
        .collect()
}

fn nav_item(
    key: &'static str,
    glyph: &'static Icon,
    label: &'static str,
    route: Route,
    current: &Route,
    t: AwTheme,
) -> El {
    // Upstream deliberately keeps router-active nav entries the same #555 as
    // inactive entries; activity state is carried by the page, not the navbar.
    let _active = std::mem::discriminant(&route) == std::mem::discriminant(current)
        || matches!((&route, current), (Route::Buckets, Route::Bucket { .. }));
    row()
        .center_y()
        .child(icon(glyph, 16.0).color(t.nav_text).ml(4.0).mr(4.0))
        .child(text(label).font(type_::nav()).color(t.nav_text))
        .key(key)
        .role("link")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .mx(3.0)
        .px(12.0)
        .py(8.0)
        .radius(8.0)
        .hover_fill(t.nav_hover)
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.set_route(route.clone());
        })
}

fn brand(t: AwTheme) -> El {
    row()
        .center_y()
        .role("link")
        .label("Acta home")
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .child(el().size(30.0, 30.0).pixels(logo_pixels()))
        .child(
            text("Acta")
                .font(type_::brand())
                .color(t.brand_text)
                .ml(8.0),
        )
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            // The upstream brand navigates to `/`, whose redirect re-reads the
            // landing-page preference rather than always opening Home.
            s.set_route(crate::cached_landing_route());
        })
}

fn nav_menu_trigger(
    key: &'static str,
    glyph: &'static Icon,
    label: &'static str,
    open: bool,
    t: AwTheme,
) -> El {
    row()
        .center_y()
        .child(icon(glyph, 16.0).color(t.nav_text).ml(4.0).mr(4.0))
        .child(text(label).font(type_::nav()).color(t.nav_text))
        .child(icon(&CARET_DOWN, 10.0).color(t.nav_text).ml(4.0))
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .mx(3.0)
        .px(12.0)
        .py(8.0)
        .radius(8.0)
        .hover_fill(t.nav_hover)
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.open_nav_menu = if open { None } else { Some(key.to_string()) };
        })
}

fn menu_route(label: impl Into<String>, route: Route) -> MenuItem {
    MenuItem::new(label).on_select(move |s: &mut AppState| {
        s.set_route(route.clone());
        s.open_nav_menu = None;
        s.nav_drawer_open = false;
    })
}

fn dev_tools_visible(devmode: bool) -> Vec<&'static str> {
    if devmode {
        vec![
            "nav.aiSummary",
            "nav.trends",
            "nav.report",
            "nav.alerts",
            "nav.timespiral",
            "nav.graph",
        ]
    } else {
        Vec::new()
    }
}

fn tools_menu(s: &AppState, locale: &str, t: AwTheme, k: &Kit, layer: &mut Vec<El>) -> El {
    const KEY: &str = "nav-tools-menu";
    let open = s.open_nav_menu.as_deref() == Some(KEY);
    let devmode = crate::pages::settings::categories::effective_bool(s, "devmode", false);
    let mut menu = Menu::new(KEY)
        .trigger(nav_menu_trigger(
            KEY,
            &TOOLS,
            localized_shell_label(locale, "nav.tools"),
            open,
            t,
        ))
        .min_width(220.0)
        .placement(Placement::BottomEnd)
        .item(menu_route(
            localized_shell_label(locale, "nav.search"),
            Route::Search,
        ))
        .item(menu_route(
            localized_shell_label(locale, "nav.categoryBuilder"),
            Route::CategoryBuilder,
        ))
        .item(menu_route(
            localized_shell_label(locale, "nav.workReport"),
            Route::WorkReport,
        ))
        .item(menu_route(
            localized_shell_label(locale, "ui.header.billableHours"),
            Route::Billing,
        ));
    if !dev_tools_visible(devmode).is_empty() {
        menu = menu
            .item(menu_route(
                localized_shell_label(locale, "nav.aiSummary"),
                Route::AISummary,
            ))
            .item(menu_route(
                localized_shell_label(locale, "nav.trends"),
                Route::Trends { host: None },
            ))
            .item(menu_route(
                localized_shell_label(locale, "nav.report"),
                Route::Report,
            ))
            .item(menu_route(
                localized_shell_label(locale, "nav.alerts"),
                Route::Alerts,
            ))
            .item(menu_route(
                localized_shell_label(locale, "nav.timespiral"),
                Route::Timespiral,
            ));
    }
    menu = menu.item(menu_route(
        localized_shell_label(locale, "nav.query"),
        Route::Query { query: None },
    ));
    if devmode {
        menu = menu.item(menu_route(
            localized_shell_label(locale, "nav.graph"),
            Route::Graph,
        ));
    }
    menu.open(open)
        .on_close(|s: &mut AppState| {
            s.open_nav_menu = None;
        })
        .build(k, layer)
}

fn activity_menu(s: &AppState, locale: &str, t: AwTheme, k: &Kit, layer: &mut Vec<El>) -> El {
    const KEY: &str = "nav-activity-menu";
    let views = s
        .core_ready()
        .map(|core| activity_nav_views(&core.buckets))
        .unwrap_or_default();
    if views.len() == 1 {
        return nav_item(
            "nav-activity",
            &CALENDAR_DAY,
            localized_shell_label(locale, "nav.activity"),
            activity_route(&views[0].host),
            &s.route,
            t,
        );
    }

    let open = s.open_nav_menu.as_deref() == Some(KEY);
    let mut menu = Menu::new(KEY)
        .trigger(nav_menu_trigger(
            KEY,
            &CALENDAR_DAY,
            localized_shell_label(locale, "nav.activity"),
            open,
            t,
        ))
        .min_width(220.0)
        .placement(Placement::BottomStart);
    if views.is_empty() {
        let key = if s.core_ready().is_some() {
            "nav.noActivityReports"
        } else {
            "nav.loading"
        };
        menu = menu.item(MenuItem::new(localized_shell_label(locale, key)));
    } else {
        for view in &views {
            menu = menu.item(menu_route(view.name.clone(), activity_route(&view.host)));
        }
        if views.len() > 1 {
            menu = menu
                .separator_keyed("nav-activity-all-separator")
                .item(menu_route(
                    localized_shell_label(locale, "activity.allDevices"),
                    activity_route(crate::model::ALL_DEVICES),
                ));
        }
    }
    menu.open(open)
        .on_close(|s: &mut AppState| {
            s.open_nav_menu = None;
        })
        .build(k, layer)
}

fn nav_kit() -> Kit {
    crate::theme::control_kit()
}

fn mobile_nav_toggle(t: AwTheme) -> El {
    row()
        .key("nav-drawer-toggle")
        .role("button")
        .label("Toggle navigation")
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .size(40.0, 40.0)
        .radius(8.0)
        .hover_fill(t.nav_hover)
        .child(icon(&BARS, 20.0).color(t.nav_text))
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            s.nav_drawer_open = !s.nav_drawer_open;
            s.open_nav_menu = None;
        })
}

fn drawer_nav_item(
    key: &'static str,
    glyph: &'static Icon,
    label: &'static str,
    route: Route,
    current: &Route,
    t: AwTheme,
) -> El {
    nav_item(key, glyph, label, route, current, t).w_full()
}

fn nav_drawer_width(window_width: f32) -> f32 {
    (window_width * 0.85).min(320.0)
}

fn nav_drawer_overlay(
    s: &AppState,
    locale: &str,
    t: AwTheme,
    k: &Kit,
    window_width: f32,
    menu_layer: &mut Vec<El>,
) -> Option<El> {
    if !s.nav_drawer_open {
        return None;
    }
    let width = nav_drawer_width(window_width);
    let title = localized_shell_label(locale, "app.name");
    let mut items = col()
        .key("nav-drawer-items")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .px(8.0)
        .py(4.0)
        .child(activity_menu(s, locale, t, k, menu_layer).w_full())
        .child(drawer_nav_item(
            "nav-drawer-timeline",
            &STREAM,
            localized_shell_label(locale, "nav.timeline"),
            Route::Timeline,
            &s.route,
            t,
        ))
        .child(drawer_nav_item(
            "nav-drawer-stopwatch",
            &STOPWATCH,
            localized_shell_label(locale, "nav.stopwatch"),
            Route::Stopwatch,
            &s.route,
            t,
        ))
        .child(tools_menu(s, locale, t, k, menu_layer).w_full())
        .child(drawer_nav_item(
            "nav-drawer-raw-data",
            &DATABASE,
            localized_shell_label(locale, "nav.rawData"),
            Route::Buckets,
            &s.route,
            t,
        ))
        .child(drawer_nav_item(
            "nav-drawer-settings",
            &COG,
            localized_shell_label(locale, "nav.settings"),
            Route::Settings {
                group: SettingsGroup::General,
                builder_open: false,
            },
            &s.route,
            t,
        ));
    items = items.mb(8.0);

    let panel = col()
        .key("nav-drawer")
        .role("dialog")
        .label(title)
        .modal(true, |s: &mut AppState| {
            s.nav_drawer_open = false;
            s.open_nav_menu = None;
        })
        .w(width)
        .h_full()
        .fill(t.surface)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border_light)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .px(16.0)
                .py(12.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .child(text(title).font(type_::h5()).color(t.text))
                .child(
                    text("×")
                        .font(type_::h5())
                        .color(t.text_muted)
                        .key("nav-drawer-close")
                        .role("button")
                        .label("Close navigation")
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            s.nav_drawer_open = false;
                            s.open_nav_menu = None;
                        }),
                ),
        )
        .child(items)
        // Keep presses inside the panel from falling through to the backdrop.
        .on_press(|_s: &mut AppState, _tx: &mut Tx| {});

    Some(
        row()
            .key("nav-drawer-backdrop")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .w_full()
            .h_full()
            .fill(rune::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.45,
            })
            .child(panel)
            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                s.nav_drawer_open = false;
                s.open_nav_menu = None;
            }),
    )
}

pub fn header(s: &AppState, t: AwTheme, k: &Kit, layer: &mut Vec<El>, window_width: f32) -> El {
    let locale = shell_locale(s);
    if window_width < 992.0 {
        if s.nav_drawer_open {
            let mut menu_layer = Vec::new();
            if let Some(drawer) =
                nav_drawer_overlay(s, &locale, t, k, window_width, &mut menu_layer)
            {
                layer.push(drawer);
                layer.extend(menu_layer);
            }
        }
        return row()
            .key("top-nav")
            .w_full()
            .h(56.0)
            .px(16.0)
            .center_y()
            .fill(t.surface)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
            .child(brand(t))
            .child(spacer())
            .child(mobile_nav_toggle(t));
    }

    row()
        .key("top-nav")
        .w_full()
        .h(56.0)
        .px(16.0)
        .center_y()
        .fill(t.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .child(
            row()
                .w(330.0)
                .center_y()
                .child(activity_menu(s, &locale, t, k, layer))
                .child(nav_item(
                    "nav-timeline",
                    &STREAM,
                    localized_shell_label(&locale, "nav.timeline"),
                    Route::Timeline,
                    &s.route,
                    t,
                ))
                .child(nav_item(
                    "nav-stopwatch",
                    &STOPWATCH,
                    localized_shell_label(&locale, "nav.stopwatch"),
                    Route::Stopwatch,
                    &s.route,
                    t,
                )),
        )
        .child(spacer())
        .child(brand(t))
        .child(spacer())
        .child(
            row()
                .w(330.0)
                .center_y()
                .justify_end()
                .child(tools_menu(s, &locale, t, k, layer))
                .child(nav_item(
                    "nav-raw-data",
                    &DATABASE,
                    localized_shell_label(&locale, "nav.rawData"),
                    Route::Buckets,
                    &s.route,
                    t,
                ))
                .child(nav_item(
                    "nav-settings",
                    &COG,
                    localized_shell_label(&locale, "nav.settings"),
                    Route::Settings {
                        group: SettingsGroup::General,
                        builder_open: false,
                    },
                    &s.route,
                    t,
                )),
        )
        .on_layout(|s: &mut AppState, [_x, _y, width, _height]| {
            if width >= 992.0 {
                s.nav_drawer_open = false;
            }
        })
}

fn footer_links() -> [(&'static str, &'static str); 7] {
    [
        ("Twitter", "https://twitter.com/ActivityWatchIt"),
        ("GitHub", "https://github.com/ActivityWatch"),
        ("Reddit", "https://www.reddit.com/r/activitywatch/"),
        ("Donate", "https://activitywatch.net/donate/"),
        (
            "Report a bug",
            "https://github.com/ActivityWatch/activitywatch/issues/new/choose",
        ),
        ("Ask for help", "https://forum.activitywatch.net/c/support"),
        (
            "Vote on features",
            "https://forum.activitywatch.net/c/features",
        ),
    ]
}

fn footer_link(label: &'static str, url: &'static str, glyph: &'static Icon, t: AwTheme) -> El {
    let color = t.primary.alpha(0.8);
    row()
        .center_y()
        .child(icon(glyph, 16.0).color(color).ml(4.0).mr(4.0))
        .child(text(label).font(type_::footer_link()).color(color))
        .cursor(Cursor::Pointer)
        .role("link")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let _ = tx.open_url(url);
        })
}

pub fn footer(s: &AppState, t: AwTheme) -> El {
    let locale = shell_locale(s);
    let (host, version) = s
        .core_ready()
        .map(|core| (core.hostname.clone(), core.server_version.clone()))
        .unwrap_or_else(|| ("unknown".into(), "unknown".into()));
    col()
        .key("footer")
        .w_full()
        .px(15.0)
        .pt(16.0)
        .pb(26.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(localized_shell_label(&locale, "footer.madeWith"))
                        .font(type_::footer())
                        .color(t.footer_text),
                )
                .child(
                    icon(&HEART, 12.0)
                        .color(t.footer_heart)
                        .ml(7.0)
                        .mr(5.0)
                        .cursor(Cursor::Pointer)
                        .role("link")
                        .label(localized_shell_label(&locale, "footer.donate"))
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .on_press(|_s: &mut AppState, tx: &mut Tx| {
                            let _ = tx.open_url("https://activitywatch.net/donate/");
                        }),
                )
                .child(
                    text(localized_shell_label(&locale, "footer.byDevs"))
                        .font(type_::footer())
                        .color(t.footer_text),
                ),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .pt(9.0)
                .child(
                    text(localized_shell_label(&locale, "footer.host"))
                        .font(type_::footer_meta_bold())
                        .color(t.footer_muted),
                )
                .child(
                    text(format!(" {host}"))
                        .font(type_::footer_meta())
                        .color(t.footer_muted),
                )
                .child(el().w(8.0).h(1.0))
                .child(
                    text(localized_shell_label(&locale, "footer.version"))
                        .font(type_::footer_meta_bold())
                        .color(t.footer_muted),
                )
                .child(
                    text(format!(" {version}"))
                        .font(type_::footer_meta())
                        .color(t.footer_muted),
                ),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .pt(12.0)
                .child(
                    row()
                        .gap(16.0)
                        .center_y()
                        .child(footer_link(
                            localized_shell_label(&locale, "footer.twitter"),
                            footer_links()[0].1,
                            &TWITTER,
                            t,
                        ))
                        .child(footer_link(
                            localized_shell_label(&locale, "footer.github"),
                            footer_links()[1].1,
                            &GITHUB,
                            t,
                        ))
                        .child(footer_link(
                            localized_shell_label(&locale, "footer.reddit"),
                            footer_links()[2].1,
                            &REDDIT,
                            t,
                        ))
                        .child(footer_link(
                            localized_shell_label(&locale, "footer.donate"),
                            footer_links()[3].1,
                            &HAND_HOLDING_HEART,
                            t,
                        )),
                )
                .child(
                    row()
                        .gap(16.0)
                        .center_y()
                        .child(footer_link(
                            localized_shell_label(&locale, "footer.reportBug"),
                            footer_links()[4].1,
                            &BUG,
                            t,
                        ))
                        .child(footer_link(
                            localized_shell_label(&locale, "footer.askHelp"),
                            footer_links()[5].1,
                            &QUESTION_CIRCLE,
                            t,
                        ))
                        .child(footer_link(
                            localized_shell_label(&locale, "footer.voteFeatures"),
                            footer_links()[6].1,
                            &VOTE_YEA,
                            t,
                        )),
                ),
        )
}

fn push_modal_overlays(s: &AppState, t: AwTheme, overlays: &mut Vec<El>) {
    if matches!(
        s.route,
        Route::Settings {
            group: SettingsGroup::Categorization,
            ..
        }
    ) {
        if let Some(modal) = crate::pages::settings::categories::settings_category_modal(s, t) {
            overlays.push(modal);
        }
        if let Some(modal) = crate::pages::settings::categories::settings_category_set_modal(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::CategoryBuilder) {
        if let Some(modal) = crate::pages::category_builder::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Stopwatch) {
        if let Some(modal) = crate::pages::stopwatch::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Bucket { .. }) {
        if let Some(modal) = crate::pages::bucket_detail::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Timeline) {
        if let Some(modal) = crate::pages::timeline::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Buckets) {
        if let Some(modal) = crate::pages::buckets::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Activity { .. }) {
        if let Some(modal) = crate::pages::activity::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
    if matches!(s.route, Route::Query { .. }) {
        if let Some(modal) = crate::pages::query::modal_overlay(s, t) {
            overlays.push(modal);
        }
    }
}

pub fn shell(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let content = crate::pages::view(s, cx, t);
    let mut overlays = Vec::new();
    let kit = nav_kit();
    let frame = col()
        .key("app-shell")
        .w_full()
        .h_full()
        .fill(t.background)
        .child(header(s, t, &kit, &mut overlays, cx.window_size().0))
        .child(
            col()
                .key("main-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .items_center()
                .child({
                    let full_container = crate::route_uses_full_container(&s.route);
                    let setting =
                        crate::pages::settings::categories::effective_f64(s, "contentWidth", 0.0);
                    let max_width =
                        crate::resolved_content_width(setting, full_container, cx.window_size().0);
                    let mut container = col().key("main-container").w_full();
                    if let Some(max_width) = max_width {
                        container = container.max_w(max_width);
                    }
                    container.pt(16.0).child(
                        col()
                            .key("content-inset")
                            .w_full()
                            .px(8.0)
                            .child(crate::pages::notifications::view(s, t))
                            .child(content),
                    )
                })
                .child({
                    // Upstream's footer is a separate Bootstrap `.container`,
                    // not part of the contentWidth-controlled `.aw-content`.
                    let mut footer_container = col().key("footer-container").w_full();
                    if let Some(max_width) =
                        crate::resolved_content_width(0.0, false, cx.window_size().0)
                    {
                        footer_container = footer_container.max_w(max_width);
                    }
                    footer_container.child(footer(s, t))
                }),
        );
    // Modal scrims must paint above navigation menus as well as page content.
    push_modal_overlays(s, t, &mut overlays);
    rune_kit::root(frame, overlays)
}

pub fn page_card(key: &'static str, t: AwTheme) -> El {
    col()
        .key(key)
        .w_full()
        .padding(16.0)
        .radius(5.0)
        .fill(t.surface)
        .border(1.0, t.border)
        // Bootstrap's border box reserves the border before applying p-3.
        .border_layout()
}

pub fn page_title(title: impl Into<String>, t: AwTheme) -> El {
    text(title.into()).font(type_::h3()).color(t.text)
}

pub fn section_title(title: impl Into<String>, t: AwTheme) -> El {
    text(title.into()).font(type_::h4()).color(t.text)
}

pub fn divider(t: AwTheme) -> El {
    hairline(t.border_light).w_full()
}

#[cfg(test)]
mod tests {
    use super::{activity_nav_views, dev_tools_visible, footer_links, localized_shell_label};

    #[test]
    fn activity_nav_views_follow_upstream_host_type_rules() {
        let mut buckets = std::collections::HashMap::new();
        for (id, bucket_type, host) in [
            ("aw-watcher-window_laptop", "currentwindow", "laptop"),
            ("aw-watcher-afk_laptop", "afkstatus", "laptop"),
            ("aw-watcher-android_phone", "currentwindow", "phone"),
            ("aw-watcher-window_unknown", "currentwindow", "unknown"),
        ] {
            buckets.insert(
                id.to_string(),
                aw_models::Bucket {
                    bid: None,
                    id: id.into(),
                    created: None,
                    _type: bucket_type.into(),
                    client: "test".into(),
                    hostname: host.into(),
                    data: Default::default(),
                    metadata: Default::default(),
                    events: None,
                    last_updated: None,
                },
            );
        }
        let views = activity_nav_views(&buckets);
        assert_eq!(views.len(), 2);
        assert!(
            views
                .iter()
                .any(|view| view.name == "laptop" && view.host == "laptop" && !view.android)
        );
        assert!(
            views
                .iter()
                .any(|view| view.name == "phone (Android)" && view.host == "phone" && view.android)
        );
    }

    #[test]
    fn dev_only_tools_match_upstream_visibility() {
        assert!(dev_tools_visible(false).is_empty());
        assert_eq!(
            dev_tools_visible(true),
            [
                "nav.aiSummary",
                "nav.trends",
                "nav.report",
                "nav.alerts",
                "nav.timespiral",
                "nav.graph"
            ]
        );
    }

    #[test]
    fn shell_labels_come_from_upstream_locale_catalogs() {
        assert_eq!(localized_shell_label("de", "nav.activity"), "Aktivität");
        assert_eq!(localized_shell_label("fr", "nav.rawData"), "Données brutes");
        assert_eq!(
            localized_shell_label("en", "footer.reportBug"),
            "Report a bug"
        );
    }

    #[test]
    fn mobile_shell_opens_nav_drawer_and_closes_on_navigation() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut rune::Cx<crate::AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (500.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.find("nav-drawer-toggle").is_some());
        assert!(rt.find("nav-timeline").is_none());
        assert!(rt.find("nav-drawer").is_none());

        rt.click("nav-drawer-toggle");
        rt.frame(0.032);
        assert!(rt.find("nav-drawer").is_some());
        assert!(rt.find("nav-drawer-timeline").is_some());
        assert!(rt.find("nav-drawer-raw-data").is_some());

        rt.click("nav-drawer-timeline");
        rt.frame(0.048);
        assert!(matches!(rt.state.route, crate::routes::Route::Timeline));
        assert!(rt.find("nav-drawer").is_none());
    }

    #[test]
    fn nav_drawer_width_matches_bootstrap_sidebar_cap() {
        assert_eq!(super::nav_drawer_width(500.0), 320.0);
        assert_eq!(super::nav_drawer_width(300.0), 255.0);
    }

    #[test]
    fn route_navigation_closes_mobile_nav_drawer() {
        let mut state = crate::AppState::new("http://localhost:5600".into());
        state.nav_drawer_open = true;
        state.set_route(crate::routes::Route::Timeline);
        assert!(!state.nav_drawer_open);
    }

    #[test]
    fn footer_links_match_upstream_destinations() {
        let links = footer_links();
        assert_eq!(links.len(), 7);
        assert_eq!(links[0].1, "https://twitter.com/ActivityWatchIt");
        assert_eq!(links[1].1, "https://github.com/ActivityWatch");
        assert_eq!(links[2].1, "https://www.reddit.com/r/activitywatch/");
        assert_eq!(links[3].1, "https://activitywatch.net/donate/");
        assert_eq!(
            links[4].1,
            "https://github.com/ActivityWatch/activitywatch/issues/new/choose"
        );
        assert_eq!(links[5].1, "https://forum.activitywatch.net/c/support");
        assert_eq!(links[6].1, "https://forum.activitywatch.net/c/features");
    }
}
