use std::cell::RefCell;
use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use icu_calendar::{Date as IcuDate, Gregorian};
use icu_datetime::input::{DateTime as IcuDateTime, Time as IcuTime};
use icu_datetime::{FixedCalendarDateTimeFormatter, fieldsets};
use icu_locale::{Locale, locale};
use rune::{Color, Cursor, El, Icon, Key, ScrollSpec, TextEdit, Tx, col, el, row, spacer, text};

use crate::AppState;
use crate::theme::{AwTheme, awtype as type_};

pub(crate) static CALENDAR: Icon = Icon::svg(
    "calendar",
    r#"<svg viewBox="0 0 448 512"><path d="M12 192h424c6.6 0 12 5.4 12 12v260c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-260c0-6.6 5.4-12 12-12zM448 148c0 6.6-5.4 12-12 12h-424c-6.6 0-12-5.4-12-12v-36c0-26.5 21.5-48 48-48h48v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h128v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h48c26.5 0 48 21.5 48 48v36z" fill="currentColor"/></svg>"#,
);
pub(crate) static CLOCK: Icon = Icon::svg(
    "clock",
    r#"<svg viewBox="0 0 512 512"><path d="M256 8c137 0 248 111 248 248s-111 248-248 248-248-111-248-248 111-248 248-248zM313.1 358.1c5.4 3.9 12.9 2.7 16.8-2.6l28.2-38.8c3.9-5.4 2.8-12.9-2.6-16.8l-63.5-46.2v-137.7c0-6.6-5.4-12-12-12h-48c-6.6 0-12 5.4-12 12v168.3c0 3.8 1.8 7.4 4.9 9.7z" fill="currentColor"/></svg>"#,
);

/// Bootstrap's modal header close button: a 24px bold multiplication sign at
/// 50% text opacity, not a small vector icon.
pub(crate) fn modal_close_button(
    key: &'static str,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label("Close")
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(4.0)
        .child(
            text("×")
                .font(rune::tok::TextStyle::new(24.0, 700.0).lh(24.0))
                .color(Color { a: 0.5, ..t.text }),
        )
        .on_press(on_press)
}

type MonthFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::M>;
type WeekdayFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::E>;
type MediumDateTimeFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::YMDT>;
type MonthDayFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::MD>;
type LongDateFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::YMDE>;
type WeekdayYearMonthDayFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::YMDE>;
type ShortDateFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::MD>;
type YearMonthDayFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::YMD>;

thread_local! {
    static MONTH_FORMATTERS: RefCell<HashMap<String, MonthFormatter>> = RefCell::new(HashMap::new());
    static WEEKDAY_FORMATTERS: RefCell<HashMap<String, WeekdayFormatter>> = RefCell::new(HashMap::new());
    static MEDIUM_DATETIME_FORMATTERS: RefCell<HashMap<String, MediumDateTimeFormatter>> =
        RefCell::new(HashMap::new());
    static MONTH_DAY_FORMATTERS: RefCell<HashMap<String, MonthDayFormatter>> =
        RefCell::new(HashMap::new());
    static SHORT_MONTH_FORMATTERS: RefCell<HashMap<String, MonthFormatter>> =
        RefCell::new(HashMap::new());
    static LONG_DATE_FORMATTERS: RefCell<HashMap<String, LongDateFormatter>> =
        RefCell::new(HashMap::new());
    static WEEKDAY_YEAR_MONTH_DAY_FORMATTERS: RefCell<
        HashMap<String, WeekdayYearMonthDayFormatter>,
    > = RefCell::new(HashMap::new());
    static SHORT_DATE_FORMATTERS: RefCell<HashMap<String, ShortDateFormatter>> =
        RefCell::new(HashMap::new());
    static YEAR_MONTH_DAY_FORMATTERS: RefCell<HashMap<String, YearMonthDayFormatter>> =
        RefCell::new(HashMap::new());
}

fn picker_locale(locale_tag: &str) -> Locale {
    locale_tag.parse().unwrap_or_else(|_| locale!("en"))
}

fn capitalize_first(value: &str) -> String {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    first.to_uppercase().chain(chars).collect()
}

pub(crate) fn localized_month_name(month: NaiveDate, locale_tag: &str) -> String {
    let locale = picker_locale(locale_tag);
    let key = locale_tag.to_string();
    MONTH_FORMATTERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key)
            && let Ok(formatter) = MonthFormatter::try_new(locale.into(), fieldsets::M::long())
        {
            cache.insert(key.clone(), formatter);
        }
        cache
            .get(&key)
            .and_then(|formatter| {
                IcuDate::try_new_gregorian(month.year(), month.month() as u8, 1)
                    .ok()
                    .map(|date| capitalize_first(&formatter.format(&date).to_string()))
            })
            .unwrap_or_else(|| month.format("%B").to_string())
    })
}

/// Luxon `toLocaleString({ month: "long", day: "numeric" })` for the popup
/// header. Unlike util.js's picker lists, this string is not capitalized by
/// vue-datetime; locale ordering and casing come from CLDR.
fn localized_month_day(date: NaiveDate, locale_tag: &str) -> String {
    let locale = picker_locale(locale_tag);
    let key = locale_tag.to_string();
    MONTH_DAY_FORMATTERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key)
            && let Ok(formatter) = MonthDayFormatter::try_new(locale.into(), fieldsets::MD::long())
        {
            cache.insert(key.clone(), formatter);
        }
        cache
            .get(&key)
            .and_then(|formatter| {
                IcuDate::try_new_gregorian(date.year(), date.month() as u8, date.day() as u8)
                    .ok()
                    .map(|date| formatter.format(&date).to_string())
            })
            .unwrap_or_else(|| date.format("%B %-d").to_string())
    })
}

pub(crate) fn localized_short_month_name(date: NaiveDate, locale_tag: &str) -> String {
    let locale = picker_locale(locale_tag);
    let key = locale_tag.to_string();
    SHORT_MONTH_FORMATTERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key)
            && let Ok(formatter) = MonthFormatter::try_new(locale.into(), fieldsets::M::medium())
        {
            cache.insert(key.clone(), formatter);
        }
        cache
            .get(&key)
            .and_then(|formatter| {
                IcuDate::try_new_gregorian(date.year(), date.month() as u8, 1)
                    .ok()
                    .map(|date| formatter.format(&date).to_string())
            })
            .unwrap_or_else(|| date.format("%b").to_string())
    })
}

pub(crate) fn localized_long_date(date: NaiveDate, locale_tag: &str) -> String {
    let locale = picker_locale(locale_tag);
    let key = locale_tag.to_string();
    LONG_DATE_FORMATTERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key)
            && let Ok(formatter) =
                LongDateFormatter::try_new(locale.into(), fieldsets::YMDE::long())
        {
            cache.insert(key.clone(), formatter);
        }
        cache
            .get(&key)
            .and_then(|formatter| {
                IcuDate::try_new_gregorian(date.year(), date.month() as u8, date.day() as u8)
                    .ok()
                    .map(|date| formatter.format(&date).to_string())
            })
            .unwrap_or_else(|| date.format("%A, %B %-d, %Y").to_string())
    })
}

pub(crate) fn localized_short_date(date: NaiveDate, locale_tag: &str) -> String {
    let locale = picker_locale(locale_tag);
    let key = locale_tag.to_string();
    SHORT_DATE_FORMATTERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key)
            && let Ok(formatter) =
                ShortDateFormatter::try_new(locale.into(), fieldsets::MD::medium())
        {
            cache.insert(key.clone(), formatter);
        }
        cache
            .get(&key)
            .and_then(|formatter| {
                IcuDate::try_new_gregorian(date.year(), date.month() as u8, date.day() as u8)
                    .ok()
                    .map(|date| formatter.format(&date).to_string())
            })
            .unwrap_or_else(|| date.format("%b %-d").to_string())
    })
}

pub(crate) fn localized_weekday_year_month_day(date: NaiveDate, locale_tag: &str) -> String {
    let locale = picker_locale(locale_tag);
    let key = locale_tag.to_string();
    WEEKDAY_YEAR_MONTH_DAY_FORMATTERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key)
            && let Ok(formatter) =
                WeekdayYearMonthDayFormatter::try_new(locale.into(), fieldsets::YMDE::medium())
        {
            cache.insert(key.clone(), formatter);
        }
        cache
            .get(&key)
            .and_then(|formatter| {
                IcuDate::try_new_gregorian(date.year(), date.month() as u8, date.day() as u8)
                    .ok()
                    .map(|date| formatter.format(&date).to_string())
            })
            .unwrap_or_else(|| date.format("%a, %b %-d, %Y").to_string())
    })
}

pub(crate) fn localized_year_month_day(date: NaiveDate, locale_tag: &str) -> String {
    let locale = picker_locale(locale_tag);
    let key = locale_tag.to_string();
    YEAR_MONTH_DAY_FORMATTERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key)
            && let Ok(formatter) =
                YearMonthDayFormatter::try_new(locale.into(), fieldsets::YMD::medium())
        {
            cache.insert(key.clone(), formatter);
        }
        cache
            .get(&key)
            .and_then(|formatter| {
                IcuDate::try_new_gregorian(date.year(), date.month() as u8, date.day() as u8)
                    .ok()
                    .map(|date| formatter.format(&date).to_string())
            })
            .unwrap_or_else(|| date.format("%b %-d, %Y").to_string())
    })
}

pub(crate) fn localized_weekday_names(locale_tag: &str) -> Vec<String> {
    let locale = picker_locale(locale_tag);
    let key = locale_tag.to_string();
    WEEKDAY_FORMATTERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key)
            && let Ok(formatter) = WeekdayFormatter::try_new(locale.into(), fieldsets::E::short())
        {
            cache.insert(key.clone(), formatter);
        }
        if let Some(formatter) = cache.get(&key) {
            [
                icu_calendar::types::Weekday::Monday,
                icu_calendar::types::Weekday::Tuesday,
                icu_calendar::types::Weekday::Wednesday,
                icu_calendar::types::Weekday::Thursday,
                icu_calendar::types::Weekday::Friday,
                icu_calendar::types::Weekday::Saturday,
                icu_calendar::types::Weekday::Sunday,
            ]
            .into_iter()
            .map(|weekday| capitalize_first(&formatter.format(&weekday).to_string()))
            .collect()
        } else {
            ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                .into_iter()
                .map(str::to_string)
                .collect()
        }
    })
}

/// Luxon `DateTime.DATETIME_MED`: medium year/month/day plus hour and minute.
/// vue-datetime does not inherit aw-webui's app locale, so this follows the
/// operating-system browser locale just as upstream's unset Luxon locale does.
pub(crate) fn localized_medium_datetime(dt: DateTime<Local>, locale_tag: &str) -> String {
    let locale = picker_locale(locale_tag);
    let key = locale_tag.to_string();
    MEDIUM_DATETIME_FORMATTERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key)
            && let Ok(formatter) = MediumDateTimeFormatter::try_new(
                locale.into(),
                fieldsets::YMDT::medium()
                    .with_time_precision(icu_datetime::options::TimePrecision::Minute),
            )
        {
            cache.insert(key.clone(), formatter);
        }
        cache
            .get(&key)
            .and_then(|formatter| {
                let date =
                    IcuDate::try_new_gregorian(dt.year(), dt.month() as u8, dt.day() as u8).ok()?;
                let time =
                    IcuTime::try_new(dt.hour() as u8, dt.minute() as u8, dt.second() as u8, 0)
                        .ok()?;
                Some(formatter.format(&IcuDateTime { date, time }).to_string())
            })
            .unwrap_or_else(|| dt.format("%b %-d, %Y, %-H:%M").to_string())
    })
}

fn medium_datetime_display(text: &str) -> String {
    parse_editor_datetime(text)
        .map(|dt| localized_medium_datetime(dt.with_timezone(&Local), &system_picker_locale()))
        .unwrap_or_else(|_| text.to_string())
}

fn system_picker_locale() -> String {
    rune::system_languages()
        .first()
        .cloned()
        .unwrap_or_else(|| "en".to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditorDateTimeField {
    Start,
    End,
}

impl EditorDateTimeField {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::End => "end",
        }
    }
}

/// Both event editor consumers keep the two upstream computed datetime values
/// as independent editable text. Mutating one endpoint therefore preserves the
/// other endpoint and changes the duration submitted on save, including a
/// negative duration for a reversed range just as EventEditor.vue does.
pub(crate) trait EditorDateTimeDraft {
    fn datetime_text(&self, field: EditorDateTimeField) -> &TextEdit;
    fn datetime_text_mut(&mut self, field: EditorDateTimeField) -> &mut TextEdit;

    /// Mark a popup commit as an upstream setter write even when the chosen
    /// value formats to the same visible second as the original endpoint.
    fn datetime_committed(&mut self, _field: EditorDateTimeField) {}
}

/// EventEditor's datetime computed values use moment().format(): second
/// precision in the browser's local offset, not the server's UTC `Z` form.
pub(crate) fn format_editor_datetime(dt: DateTime<Local>) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

/// Parse the shared raw local-offset endpoint text, returning the original
/// text and chrono error separately so callers can interpolate their localized
/// `ui.eventEditor.invalidDatetime` catalog message without reparsing.
pub(crate) fn parse_editor_datetime_parts(text: &str) -> Result<DateTime<Utc>, (String, String)> {
    DateTime::parse_from_rfc3339(text.trim())
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|err| (text.to_string(), err.to_string()))
}

pub(crate) fn parse_editor_datetime(text: &str) -> Result<DateTime<Utc>, String> {
    parse_editor_datetime_parts(text)
        .map_err(|(text, err)| format!("Invalid datetime \"{text}\": {err}"))
}

fn new_popup_local_datetime() -> DateTime<Local> {
    // vue-datetime seeds an empty/invalid popup from the current time with
    // seconds and milliseconds cleared (`newPopupDatetime`).
    let now = crate::clock::now_local();
    let whole_minute = now.with_second(0).unwrap_or(now);
    whole_minute.with_nanosecond(0).unwrap_or(whole_minute)
}

pub(crate) fn draft_local_datetime<D: EditorDateTimeDraft>(
    draft: &D,
    field: EditorDateTimeField,
) -> DateTime<Local> {
    parse_editor_datetime(&draft.datetime_text(field).text)
        .map(|dt| dt.with_timezone(&Local))
        .unwrap_or_else(|_| new_popup_local_datetime())
}

fn utc_for_wall_with_offset(naive: chrono::NaiveDateTime, offset_seconds: i32) -> DateTime<Utc> {
    Utc.from_utc_datetime(&(naive - Duration::seconds(i64::from(offset_seconds))))
}

fn local_offset_at_utc(instant: DateTime<Utc>) -> i32 {
    instant.with_timezone(&Local).offset().local_minus_utc()
}

/// Luxon `fixOffset`, used by `DateTime.set` in vue-datetime. The provisional
/// offset is the offset of the datetime being mutated, which determines which
/// side of an ambiguous fall-back wall time is preserved. Nonexistent
/// spring-forward wall times move by the offset delta rather than clamping to
/// the first valid minute.
fn resolve_local_wall_with_offset(
    date: NaiveDate,
    time: NaiveTime,
    provisional_offset: i32,
) -> Option<DateTime<Local>> {
    let naive = date.and_time(time);
    let mut utc_guess = utc_for_wall_with_offset(naive, provisional_offset);
    let offset_at_guess = local_offset_at_utc(utc_guess);
    if provisional_offset == offset_at_guess {
        return Some(utc_guess.with_timezone(&Local));
    }

    utc_guess = utc_guess - Duration::seconds(i64::from(offset_at_guess - provisional_offset));
    let offset_at_adjusted = local_offset_at_utc(utc_guess);
    let final_instant = if offset_at_guess == offset_at_adjusted {
        utc_guess
    } else {
        utc_for_wall_with_offset(naive, offset_at_guess.min(offset_at_adjusted))
    };
    Some(final_instant.with_timezone(&Local))
}

fn write_editor_datetime(edit: &mut TextEdit, dt: DateTime<Local>) {
    edit.replace_text(format_editor_datetime(dt));
}

pub(crate) fn shift_month(month: NaiveDate, delta: i32) -> NaiveDate {
    let month0 = month.month0() as i32 + delta;
    let year = month.year() + month0.div_euclid(12);
    let month1 = month0.rem_euclid(12) as u32 + 1;
    NaiveDate::from_ymd_opt(year, month1, 1).unwrap_or(month)
}

/// vue-datetime passes Luxon's unset `Settings.defaultLocale` (null) to
/// weekstart, whose documented fallback is Monday. That makes EventEditor's
/// calendar Monday-first even on systems whose regional week starts Sunday.
fn calendar_first_cell(month: NaiveDate) -> NaiveDate {
    month - Duration::days(month.weekday().num_days_from_monday() as i64)
}

/// Number of Monday-first rows in vue-datetime's variable-height month grid.
fn calendar_week_count(month: NaiveDate) -> usize {
    let first_cell = calendar_first_cell(month);
    ((shift_month(month, 1) - first_cell).num_days() as usize).div_ceil(7)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditorDateTimeStep {
    Year,
    Month,
    Date,
    Time,
}

/// Ephemeral vue-datetime popup state. The draft endpoint is not mutated while
/// the user navigates year/month/date/time; only the final time-step confirm
/// writes it, matching `newDatetime` in DatetimePopup.vue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EditorDateTimePickerState {
    pub field: EditorDateTimeField,
    pub datetime: DateTime<Local>,
    pub step: EditorDateTimeStep,
    pub calendar_month: NaiveDate,
    /// FlowManager's diversion back to date after the header year/month links.
    pub diversion_date: bool,
    /// Apply the mounted-hook list centring after layout, like vue-datetime.
    pub pending_year_scroll: bool,
    pub pending_month_scroll: bool,
    pub pending_time_scroll: bool,
}

impl EditorDateTimePickerState {
    fn new(field: EditorDateTimeField, datetime: DateTime<Local>) -> Self {
        let month = datetime
            .date_naive()
            .with_day(1)
            .unwrap_or_else(|| datetime.date_naive());
        Self {
            field,
            datetime,
            step: EditorDateTimeStep::Date,
            calendar_month: month,
            diversion_date: false,
            pending_year_scroll: false,
            pending_month_scroll: false,
            pending_time_scroll: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditorDateTimeAction {
    Open(EditorDateTimeField),
    ShowYear,
    ShowMonth,
    ShiftMonth(i32),
    ChooseYear(i32),
    ChooseMonth(u32),
    ChooseDate(NaiveDate),
    ChooseHour(u32),
    ChooseMinute(u32),
    Confirm,
    Cancel,
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let Some(next) = NaiveDate::from_ymd_opt(next_year, next_month, 1) else {
        return 28;
    };
    (next - Duration::days(1)).day()
}

fn resolve_like(
    current: DateTime<Local>,
    date: NaiveDate,
    time: NaiveTime,
) -> Option<DateTime<Local>> {
    resolve_local_wall_with_offset(date, time, current.offset().local_minus_utc())
}

fn set_year(current: DateTime<Local>, year: i32) -> Option<DateTime<Local>> {
    let date = current.date_naive();
    let day = date.day().min(days_in_month(year, date.month()));
    resolve_like(
        current,
        NaiveDate::from_ymd_opt(year, date.month(), day)?,
        current.time(),
    )
}

fn set_month(current: DateTime<Local>, month: u32) -> Option<DateTime<Local>> {
    let date = current.date_naive();
    let day = date.day().min(days_in_month(date.year(), month));
    resolve_like(
        current,
        NaiveDate::from_ymd_opt(date.year(), month, day)?,
        current.time(),
    )
}

fn set_date_part(current: DateTime<Local>, date: NaiveDate) -> Option<DateTime<Local>> {
    resolve_like(current, date, current.time())
}

fn set_time_part(
    current: DateTime<Local>,
    hour: Option<u32>,
    minute: Option<u32>,
) -> Option<DateTime<Local>> {
    let time = NaiveTime::from_hms_opt(
        hour.unwrap_or_else(|| current.hour()),
        minute.unwrap_or_else(|| current.minute()),
        current.second(),
    )?;
    resolve_like(current, current.date_naive(), time)
}

fn write_picker_datetime<D: EditorDateTimeDraft>(
    draft: &mut D,
    field: EditorDateTimeField,
    datetime: DateTime<Local>,
) {
    write_editor_datetime(draft.datetime_text_mut(field), datetime);
}

fn reset_calendar_to_datetime(picker: &mut EditorDateTimePickerState) {
    let date = picker.datetime.date_naive();
    picker.calendar_month = date.with_day(1).unwrap_or(date);
}

/// Apply one picker action. `Open` seeds a fresh ephemeral popup unless that
/// field is already open; `Cancel`, Escape and Tab discard it. Confirmation
/// advances date -> time ->
/// commit, with header year/month diversions returning to date exactly like
/// vue-datetime's FlowManager.
pub(crate) fn apply_action<D: EditorDateTimeDraft>(
    draft: Option<&mut D>,
    picker: &mut Option<EditorDateTimePickerState>,
    busy: bool,
    action: EditorDateTimeAction,
) {
    if busy {
        return;
    }
    match action {
        EditorDateTimeAction::Open(field) => {
            // vue-datetime's open handler is idempotent (`isOpen = true`): focus
            // and click both fire when the input is pressed, without resetting
            // the mounted popup or closing it on the second event.
            if picker.as_ref().is_some_and(|state| state.field == field) {
                return;
            }
            let seed = draft
                .as_ref()
                .map(|draft| draft_local_datetime(*draft, field))
                .unwrap_or_else(new_popup_local_datetime);
            *picker = Some(EditorDateTimePickerState::new(field, seed));
        }
        EditorDateTimeAction::Cancel => {
            *picker = None;
        }
        EditorDateTimeAction::ShowYear => {
            if let Some(state) = picker.as_mut() {
                state.step = EditorDateTimeStep::Year;
                state.diversion_date = true;
                state.pending_year_scroll = true;
            }
        }
        EditorDateTimeAction::ShowMonth => {
            if let Some(state) = picker.as_mut() {
                state.step = EditorDateTimeStep::Month;
                state.diversion_date = true;
                state.pending_month_scroll = true;
            }
        }
        EditorDateTimeAction::ShiftMonth(delta) => {
            if let Some(state) = picker.as_mut() {
                state.calendar_month = shift_month(state.calendar_month, delta);
            }
        }
        EditorDateTimeAction::ChooseYear(year) => {
            if let Some(state) = picker.as_mut()
                && let Some(datetime) = set_year(state.datetime, year)
            {
                state.datetime = datetime;
            }
        }
        EditorDateTimeAction::ChooseMonth(month) => {
            if let Some(state) = picker.as_mut()
                && let Some(datetime) = set_month(state.datetime, month)
            {
                state.datetime = datetime;
            }
        }
        EditorDateTimeAction::ChooseDate(date) => {
            if let Some(state) = picker.as_mut()
                && let Some(datetime) = set_date_part(state.datetime, date)
            {
                state.datetime = datetime;
            }
        }
        EditorDateTimeAction::ChooseHour(hour) => {
            if let Some(state) = picker.as_mut()
                && let Some(datetime) = set_time_part(state.datetime, Some(hour), None)
            {
                state.datetime = datetime;
            }
        }
        EditorDateTimeAction::ChooseMinute(minute) => {
            if let Some(state) = picker.as_mut()
                && let Some(datetime) = set_time_part(state.datetime, None, Some(minute))
            {
                state.datetime = datetime;
            }
        }
        EditorDateTimeAction::Confirm => {
            let Some(state) = picker.as_mut() else {
                return;
            };
            if state.diversion_date
                || matches!(
                    state.step,
                    EditorDateTimeStep::Year | EditorDateTimeStep::Month
                )
            {
                state.step = EditorDateTimeStep::Date;
                state.diversion_date = false;
                reset_calendar_to_datetime(state);
                return;
            }
            match state.step {
                EditorDateTimeStep::Date => {
                    state.step = EditorDateTimeStep::Time;
                    state.pending_time_scroll = true;
                }
                EditorDateTimeStep::Time => {
                    if let Some(draft) = draft {
                        write_picker_datetime(draft, state.field, state.datetime);
                        draft.datetime_committed(state.field);
                    }
                    *picker = None;
                }
                EditorDateTimeStep::Year | EditorDateTimeStep::Month => unreachable!(),
            }
        }
    }
}

fn picker_button(
    key: String,
    label: String,
    accessibility_label: Option<String>,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let mut button = el()
        .key(key)
        .role("button")
        .label(accessibility_label.unwrap_or_else(|| label.clone()))
        .focusable(enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .px(5.0)
        .py(1.0)
        .radius(3.0)
        .focus_ring(2.0, 2.0, t.primary)
        .child(text(label).font(type_::small()).color(t.text_muted));
    if enabled {
        button = button
            .focus_on_press()
            .press_on_return()
            .hover_fill(t.surface_muted)
            .on_press(on_press);
    }
    button
}

fn input_shell(child: El, width: f32, t: AwTheme) -> El {
    // vue-datetime does not use a Bootstrap form-control class. This is the
    // browser-native text input chrome: 2px inset border, square corners, and
    // only 2px horizontal padding.
    el().w(width)
        .h(30.0)
        .px(2.0)
        .center_y()
        .fill(t.surface)
        .border(1.0, t.border)
        .child(child)
}

/// One labeled editor endpoint row. Upstream's visible input displays Luxon's
/// medium datetime and opens the popup on click; it is not a raw RFC3339 edit
/// field. The raw endpoint remains in the draft and is written atomically when
/// the popup confirms.
pub(crate) fn datetime_input_row(
    key_prefix: &str,
    label: &'static str,
    field: EditorDateTimeField,
    edit: &TextEdit,
    busy: bool,
    t: AwTheme,
    action: impl Fn(&mut AppState, EditorDateTimeAction) + Copy + 'static,
) -> El {
    let field_name = field.name();
    let display = if parse_editor_datetime(&edit.text).is_ok() {
        medium_datetime_display(&edit.text)
    } else {
        String::new()
    };
    let mut input = el()
        .key(format!("{key_prefix}-{field_name}-datetime-input"))
        .role("textbox")
        .label(label)
        .focusable(!busy)
        .disabled(busy)
        .cursor(if busy {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .w_full()
        .h(29.0)
        .center_y()
        .child(
            text(display)
                .font(type_::body())
                .color(if busy { t.text_muted } else { t.text }),
        );
    if !busy {
        input = input
            .focus_on_press()
            .press_on_return()
            .on_focus_change(move |s: &mut AppState, focused, tx| {
                if focused {
                    action(s, EditorDateTimeAction::Open(field));
                    // vue-datetime immediately blurs the input after opening.
                    tx.blur();
                }
            })
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                action(s, EditorDateTimeAction::Open(field));
                tx.blur();
            });
    }

    row()
        .w_full()
        .center_y()
        .child(
            text(label)
                .font(rune::tok::TextStyle {
                    weight: 700.0,
                    ..type_::body()
                })
                .color(t.text)
                .w(130.0),
        )
        .child(
            input_shell(input, 183.0, t).key(format!("{key_prefix}-{field_name}-datetime-shell")),
        )
}

fn list_item(
    key: String,
    label: String,
    selected: bool,
    enabled: bool,
    width: f32,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let size = if selected { 32.0 } else { 20.0 };
    let color = if selected {
        t.primary
    } else if enabled {
        t.text
    } else {
        t.text.alpha(0.4)
    };
    let mut item = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .w(width)
        .py(10.0)
        .center()
        .hover_fill(t.surface_muted)
        .radius(2.0)
        .child(
            text(label)
                .font(rune::tok::TextStyle::new(size, 400.0))
                .color(color),
        );
    if enabled {
        item = item.focus_on_press().press_on_return().on_press(on_press);
    }
    item
}

fn year_picker(
    key_prefix: &str,
    picker: EditorDateTimePickerState,
    busy: bool,
    t: AwTheme,
    action: impl Fn(&mut AppState, EditorDateTimeAction) + Copy + 'static,
) -> El {
    let current_year = picker.datetime.year();
    let mut list = col().w(340.0);
    for year in (current_year - 100)..=(current_year + 100) {
        list = list.child(list_item(
            format!("{key_prefix}-year-{year}"),
            year.to_string(),
            year == current_year,
            !busy,
            340.0,
            t,
            move |s, _tx| action(s, EditorDateTimeAction::ChooseYear(year)),
        ));
    }
    let list_key = format!("{key_prefix}-year-list");
    list.key(list_key.clone())
        .h(305.0)
        .scroll(ScrollSpec::default())
}

fn month_picker(
    key_prefix: &str,
    picker: EditorDateTimePickerState,
    busy: bool,
    t: AwTheme,
    action: impl Fn(&mut AppState, EditorDateTimeAction) + Copy + 'static,
) -> El {
    let selected = picker.datetime.month();
    let year = picker.datetime.year();
    let locale = system_picker_locale();
    let mut list = col().w(340.0);
    for month in 1..=12u32 {
        let date =
            NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_else(|| picker.datetime.date_naive());
        list = list.child(list_item(
            format!("{key_prefix}-month-{month}"),
            localized_month_name(date, &locale),
            month == selected,
            !busy,
            340.0,
            t,
            move |s, _tx| action(s, EditorDateTimeAction::ChooseMonth(month)),
        ));
    }
    let list_key = format!("{key_prefix}-month-list");
    list.key(list_key.clone())
        .h(305.0)
        .scroll(ScrollSpec::default())
}

fn calendar_step(
    key_prefix: &str,
    picker: EditorDateTimePickerState,
    busy: bool,
    t: AwTheme,
    action: impl Fn(&mut AppState, EditorDateTimeAction) + Copy + 'static,
) -> El {
    let month = picker
        .calendar_month
        .with_day(1)
        .unwrap_or(picker.calendar_month);
    let selected_date = picker.datetime.date_naive();
    let mut panel = col().key(format!("{key_prefix}-calendar-step")).w(340.0);
    panel = panel.child(
        row()
            .w_full()
            .center_y()
            .px(25.0)
            .py(15.0)
            .child(picker_button(
                format!("{key_prefix}-prev-month"),
                "‹".into(),
                Some("Previous month".into()),
                !busy,
                t,
                move |s, _tx| action(s, EditorDateTimeAction::ShiftMonth(-1)),
            ))
            .child(spacer())
            .child(
                text(format!(
                    "{} {}",
                    localized_month_name(month, &system_picker_locale()),
                    month.year()
                ))
                .font(rune::tok::TextStyle::new(15.0, 400.0))
                .color(t.text),
            )
            .child(spacer())
            .child(picker_button(
                format!("{key_prefix}-next-month"),
                "›".into(),
                Some("Next month".into()),
                !busy,
                t,
                move |s, _tx| action(s, EditorDateTimeAction::ShiftMonth(1)),
            )),
    );

    let cell_w = 300.0 / 7.0;
    let mut weekdays = row().w_full().px(20.0);
    for weekday in localized_weekday_names(&system_picker_locale()) {
        weekdays = weekdays.child(
            el().w(cell_w).h(36.0).center().child(
                text(weekday)
                    .font(rune::tok::TextStyle::new(15.0, 700.0))
                    .color(t.text_muted),
            ),
        );
    }
    panel = panel.child(weekdays);

    let first_cell = calendar_first_cell(month);
    let week_count = calendar_week_count(month);
    for week in 0..week_count {
        let mut week_row = row()
            .key(format!("{key_prefix}-week-{week}"))
            .w_full()
            .px(20.0);
        for weekday in 0..7 {
            let date = first_cell + Duration::days((week * 7 + weekday) as i64);
            let in_month = date.month() == month.month() && date.year() == month.year();
            let selected = in_month && date == selected_date;
            let enabled = !busy && in_month;
            let label = if in_month {
                date.day().to_string()
            } else {
                String::new()
            };
            let mut day = el().key(format!("{key_prefix}-day-{}", date.format("%Y-%m-%d")));
            if in_month {
                day = day
                    .role("button")
                    .label(format!("Choose {}", date.format("%Y-%m-%d")));
            }
            day = day
                .focusable(enabled)
                .cursor(if enabled {
                    Cursor::Pointer
                } else {
                    Cursor::Default
                })
                .w(cell_w)
                .h(cell_w)
                .center()
                .child(
                    el().size(cell_w, cell_w)
                        .center()
                        .radius(cell_w / 2.0)
                        .fill(if selected {
                            t.primary
                        } else {
                            Color::TRANSPARENT
                        })
                        .child(
                            text(label)
                                .font(rune::tok::TextStyle::new(15.0, 300.0))
                                .color(if selected { t.on_selection } else { t.text }),
                        ),
                );
            if enabled {
                day = day.focus_on_press().press_on_return().on_press(
                    move |s: &mut AppState, _tx: &mut Tx| {
                        action(s, EditorDateTimeAction::ChooseDate(date));
                    },
                );
            }
            week_row = week_row.child(day);
        }
        panel = panel.child(week_row);
    }
    panel
}

fn time_list(
    key_prefix: &str,
    kind: &'static str,
    values: impl Iterator<Item = u32> + Clone + 'static,
    selected: u32,
    busy: bool,
    t: AwTheme,
    make_action: impl Fn(u32) -> EditorDateTimeAction + Copy + 'static,
    action: impl Fn(&mut AppState, EditorDateTimeAction) + Copy + 'static,
) -> El {
    let mut list = col().w(170.0);
    for value in values {
        list = list.child(list_item(
            format!("{key_prefix}-{kind}-{value:02}"),
            format!("{value:02}"),
            value == selected,
            !busy,
            170.0,
            t,
            move |s, _tx| action(s, make_action(value)),
        ));
    }
    let list_key = format!("{key_prefix}-{kind}-list");
    list.key(list_key.clone())
        .h(305.0)
        .scroll(ScrollSpec::default())
}

fn time_picker(
    key_prefix: &str,
    picker: EditorDateTimePickerState,
    busy: bool,
    t: AwTheme,
    action: impl Fn(&mut AppState, EditorDateTimeAction) + Copy + 'static,
) -> El {
    row()
        .key(format!("{key_prefix}-time-step"))
        .w(340.0)
        .h(305.0)
        .child(time_list(
            key_prefix,
            "hour",
            0..24,
            picker.datetime.hour(),
            busy,
            t,
            EditorDateTimeAction::ChooseHour,
            action,
        ))
        .child(time_list(
            key_prefix,
            "minute",
            0..60,
            picker.datetime.minute(),
            busy,
            t,
            EditorDateTimeAction::ChooseMinute,
            action,
        ))
}

fn action_text_button(
    key: String,
    label: &'static str,
    busy: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let mut button = el()
        .key(key)
        .role("button")
        .label(label)
        .focusable(!busy)
        .cursor(if busy {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .px(12.0)
        .py(8.0)
        .radius(2.0)
        .hover_fill(t.surface_muted)
        .focus_ring(2.0, 2.0, t.primary)
        .child(text(label).font(type_::control()).color(t.primary));
    if !busy {
        button = button.focus_on_press().press_on_return().on_press(on_press);
    }
    button
}

/// Apply vue-datetime's mounted-hook list centring after the step has mounted.
/// Rune layout observers run too early for a same-commit scroll request, so the
/// app poll performs the exact `offsetTop - 250` jump on the following frame.
pub(crate) fn apply_pending_scrolls(
    key_prefix: &str,
    picker: &mut EditorDateTimePickerState,
    tx: &mut Tx,
) -> bool {
    let mut changed = false;
    if picker.pending_year_scroll {
        tx.scroll_to_instant_f64(format!("{key_prefix}-year-list"), 0.0, 4250.0);
        picker.pending_year_scroll = false;
        changed = true;
    }
    if picker.pending_month_scroll {
        tx.scroll_to_instant_f64(
            format!("{key_prefix}-month-list"),
            0.0,
            ((f64::from(picker.datetime.month()) - 1.0) * 45.0 - 250.0).max(0.0),
        );
        picker.pending_month_scroll = false;
        changed = true;
    }
    if picker.pending_time_scroll {
        tx.scroll_to_instant_f64(
            format!("{key_prefix}-hour-list"),
            0.0,
            (f64::from(picker.datetime.hour()) * 45.0 - 250.0).max(0.0),
        );
        tx.scroll_to_instant_f64(
            format!("{key_prefix}-minute-list"),
            0.0,
            (f64::from(picker.datetime.minute()) * 45.0 - 250.0).max(0.0),
        );
        picker.pending_time_scroll = false;
        changed = true;
    }
    if changed {
        // The pending bits are bookkeeping for this one-shot scroll, not visual
        // state; rebuilding here would remount the list and discard the request.
        tx.live_only();
    }
    changed
}

/// Full vue-datetime datetime popup: fixed translucent overlay, indigo header,
/// year/month/date/time steps, Escape/Tab cancel and Enter advance. ActivityWatch
/// always uses type="datetime" with 24-hour one-minute steps, no min/max and no
/// auto-advance, so those unused vue-datetime options are intentionally absent.
pub(crate) fn datetime_popup(
    key_prefix: &str,
    picker: EditorDateTimePickerState,
    busy: bool,
    t: AwTheme,
    action: impl Fn(&mut AppState, EditorDateTimeAction) + Copy + 'static,
) -> El {
    let year = picker.datetime.year();
    let date_label = localized_month_day(picker.datetime.date_naive(), &system_picker_locale());
    let mut header = col()
        .w_full()
        .px(24.0)
        .py(16.0)
        .fill(t.primary)
        .child(
            el().key(format!("{key_prefix}-show-year"))
                .role("button")
                .label("Choose year")
                .focusable(!busy)
                .cursor(Cursor::Pointer)
                .child(
                    text(year.to_string())
                        .font(rune::tok::TextStyle::new(14.0, 300.0))
                        .color(t.on_selection.alpha(0.75)),
                )
                .focus_on_press()
                .press_on_return()
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    action(s, EditorDateTimeAction::ShowYear);
                }),
        )
        .child(
            el().key(format!("{key_prefix}-show-month"))
                .role("button")
                .label("Choose month")
                .focusable(!busy)
                .cursor(Cursor::Pointer)
                .child(
                    text(date_label)
                        .font(rune::tok::TextStyle::new(32.0, 400.0))
                        .color(t.on_selection),
                )
                .focus_on_press()
                .press_on_return()
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    action(s, EditorDateTimeAction::ShowMonth);
                }),
        );

    if busy {
        // Busy keeps the popup visible but inert, as the parent modal does.
        header = header.inert();
    }

    let body = match picker.step {
        EditorDateTimeStep::Year => year_picker(key_prefix, picker, busy, t, action),
        EditorDateTimeStep::Month => month_picker(key_prefix, picker, busy, t, action),
        EditorDateTimeStep::Date => calendar_step(key_prefix, picker, busy, t, action),
        EditorDateTimeStep::Time => time_picker(key_prefix, picker, busy, t, action),
    };

    let panel = crate::ui::picker_motion(col().key(format!("{key_prefix}-datetime-popup")))
        .role("dialog")
        .label("Choose date and time")
        .modal(true, move |s: &mut AppState| {
            action(s, EditorDateTimeAction::Cancel);
        })
        .on_key_preview(
            move |s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| match ev.key {
                Key::Escape | Key::Tab => {
                    action(s, EditorDateTimeAction::Cancel);
                    true
                }
                Key::Enter => {
                    let _ = tx;
                    action(s, EditorDateTimeAction::Confirm);
                    true
                }
                _ => false,
            },
        )
        .key_layer(
            move |s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| match ev.key {
                Key::Escape | Key::Tab => {
                    action(s, EditorDateTimeAction::Cancel);
                    true
                }
                Key::Enter => {
                    let _ = tx;
                    action(s, EditorDateTimeAction::Confirm);
                    true
                }
                _ => false,
            },
        )
        .w(340.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .radius(4.0)
        .box_shadow(rune::Shadow {
            x: 0.0,
            y: 8.0,
            blur: 24.0,
            spread: 0.0,
            color: t.shadow,
            inset: false,
        })
        .child(header)
        .child(body)
        .child(
            row()
                .w_full()
                .justify_end()
                .pl(30.0)
                .pr(20.0)
                .pb(10.0)
                .gap(4.0)
                .child(action_text_button(
                    format!("{key_prefix}-cancel"),
                    "Cancel",
                    busy,
                    t,
                    move |s, _tx| action(s, EditorDateTimeAction::Cancel),
                ))
                .child(action_text_button(
                    format!("{key_prefix}-confirm"),
                    "Ok",
                    busy,
                    t,
                    move |s, _tx| {
                        action(s, EditorDateTimeAction::Confirm);
                    },
                )),
        );

    crate::ui::picker_scrim_motion(
        el().key(format!("{key_prefix}-datetime-overlay"))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(t.scrim),
    )
    .center()
    .child(panel)
}

#[cfg(test)]
mod localization_tests {
    use super::*;

    #[test]
    fn picker_names_follow_browser_intl_and_vue_datetime_capitalization() {
        assert_eq!(
            localized_month_name(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(), "fr"),
            "Janvier"
        );
        assert_eq!(
            localized_month_name(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(), "de-DE"),
            "Januar"
        );
        assert_eq!(localized_weekday_names("fr")[0], "Lun.");
        assert_eq!(localized_weekday_names("en-US")[0], "Mon");
        assert_eq!(
            localized_month_day(NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(), "fr"),
            "15 juin"
        );
        assert_eq!(
            localized_month_day(NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(), "en-US"),
            "June 15"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Draft {
        start: TextEdit,
        end: TextEdit,
    }

    impl EditorDateTimeDraft for Draft {
        fn datetime_text(&self, field: EditorDateTimeField) -> &TextEdit {
            match field {
                EditorDateTimeField::Start => &self.start,
                EditorDateTimeField::End => &self.end,
            }
        }

        fn datetime_text_mut(&mut self, field: EditorDateTimeField) -> &mut TextEdit {
            match field {
                EditorDateTimeField::Start => &mut self.start,
                EditorDateTimeField::End => &mut self.end,
            }
        }
    }

    fn draft() -> Draft {
        Draft {
            start: TextEdit::new("2024-06-15T13:45:30+00:00"),
            end: TextEdit::new("2024-06-15T14:45:30+00:00"),
        }
    }

    #[test]
    fn local_offset_text_round_trips_the_same_instant() {
        let timestamp = DateTime::parse_from_rfc3339("2024-06-15T13:45:30+00:00")
            .expect("timestamp")
            .with_timezone(&Utc);
        let text = format_editor_datetime(timestamp.with_timezone(&Local));
        assert_eq!(
            parse_editor_datetime(&text).expect("parse editor datetime"),
            timestamp
        );
        assert!(!text.ends_with('Z'));
    }

    #[test]
    fn picker_toggle_seeds_ephemeral_state_and_busy_actions_do_nothing() {
        let mut draft = draft();
        let mut picker = None;
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Open(EditorDateTimeField::End),
        );
        let state = picker.expect("picker opens");
        assert_eq!(state.field, EditorDateTimeField::End);
        assert_eq!(state.step, EditorDateTimeStep::Date);
        let expected = draft_local_datetime(&draft, EditorDateTimeField::End);
        assert_eq!(state.datetime, expected);
        assert_eq!(
            state.calendar_month,
            expected.date_naive().with_day(1).unwrap()
        );

        let before = picker;
        apply_action(
            Some(&mut draft),
            &mut picker,
            true,
            EditorDateTimeAction::ChooseHour(3),
        );
        assert_eq!(picker, before);
    }

    #[test]
    fn popup_confirm_flow_writes_only_after_time_step() {
        let mut draft = draft();
        let mut picker = None;
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Open(EditorDateTimeField::Start),
        );
        let original = draft.start.text.clone();
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::ChooseDate(NaiveDate::from_ymd_opt(2024, 7, 20).unwrap()),
        );
        assert_eq!(draft.start.text, original, "date choice is ephemeral");
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Confirm,
        );
        assert_eq!(picker.expect("time step").step, EditorDateTimeStep::Time);
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::ChooseHour(9),
        );
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::ChooseMinute(5),
        );
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Confirm,
        );
        assert!(picker.is_none());
        let changed = parse_editor_datetime(&draft.start.text)
            .expect("changed datetime")
            .with_timezone(&Local);
        assert_eq!(
            changed.date_naive(),
            NaiveDate::from_ymd_opt(2024, 7, 20).unwrap()
        );
        assert_eq!(changed.hour(), 9);
        assert_eq!(changed.minute(), 5);
    }

    #[test]
    fn picker_cancel_discards_ephemeral_datetime() {
        let mut draft = draft();
        let mut picker = None;
        let original = draft.start.text.clone();
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Open(EditorDateTimeField::Start),
        );
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::ChooseDate(NaiveDate::from_ymd_opt(2024, 7, 20).unwrap()),
        );
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Cancel,
        );
        assert!(picker.is_none());
        assert_eq!(draft.start.text, original);
    }

    #[test]
    fn year_header_diversion_returns_to_date_before_normal_flow() {
        let mut draft = draft();
        let mut picker = None;
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Open(EditorDateTimeField::Start),
        );
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::ShowYear,
        );
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::ChooseYear(2025),
        );
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Confirm,
        );
        let state = picker.expect("date after diversion");
        assert_eq!(state.step, EditorDateTimeStep::Date);
        assert!(!state.diversion_date);
        assert_eq!(state.datetime.year(), 2025);
    }

    #[test]
    fn repeated_open_preserves_ephemeral_popup_edits() {
        let mut draft = draft();
        let mut picker = None;
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Open(EditorDateTimeField::Start),
        );
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::ChooseHour(7),
        );
        let before = picker;
        apply_action(
            Some(&mut draft),
            &mut picker,
            false,
            EditorDateTimeAction::Open(EditorDateTimeField::Start),
        );
        assert_eq!(picker, before);
    }

    #[test]
    fn month_navigation_crosses_year_boundaries() {
        let jan = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let dec = NaiveDate::from_ymd_opt(2023, 12, 1).unwrap();
        let feb = NaiveDate::from_ymd_opt(2024, 2, 1).unwrap();
        assert_eq!(shift_month(jan, -1), dec);
        assert_eq!(shift_month(jan, 1), feb);
    }

    #[test]
    fn calendar_grid_matches_upstream_monday_fallback() {
        assert_eq!(
            calendar_first_cell(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()),
            NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
        );
        assert_eq!(
            calendar_first_cell(NaiveDate::from_ymd_opt(2023, 10, 1).unwrap()),
            NaiveDate::from_ymd_opt(2023, 9, 25).unwrap()
        );
        assert_eq!(
            calendar_week_count(NaiveDate::from_ymd_opt(2021, 2, 1).unwrap()),
            4
        );
        assert_eq!(
            calendar_week_count(NaiveDate::from_ymd_opt(2021, 5, 1).unwrap()),
            6
        );
    }

    #[test]
    fn invalid_datetime_text_is_rejected() {
        assert!(parse_editor_datetime("not a datetime").is_err());
    }

    #[test]
    fn invalid_text_popup_seed_matches_upstream_whole_minute_fallback() {
        let mut draft = draft();
        draft.start.replace_text("invalid");
        let seed = draft_local_datetime(&draft, EditorDateTimeField::Start);
        assert_eq!(seed.second(), 0);
        assert_eq!(seed.nanosecond(), 0);
    }
}
