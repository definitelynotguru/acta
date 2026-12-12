use std::cell::RefCell;
use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use icu_calendar::{Date as IcuDate, Gregorian};
use icu_datetime::{FixedCalendarDateTimeFormatter, fieldsets};
use icu_locale::{Locale, locale};
use rune::{Color, Cursor, El, Icon, TextEdit, Tx, col, el, icon, row, spacer, text, text_input};

use crate::AppState;
use crate::theme::{AwTheme, awtype as type_, rgb};

pub(crate) static CALENDAR: Icon = Icon::svg(
    "calendar",
    r#"<svg viewBox="0 0 448 512"><path d="M12 192h424c6.6 0 12 5.4 12 12v260c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-260c0-6.6 5.4-12 12-12zM448 148c0 6.6-5.4 12-12 12h-424c-6.6 0-12-5.4-12-12v-36c0-26.5 21.5-48 48-48h48v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h128v-52c0-6.6 5.4-12 12-12h40c6.6 0 12 5.4 12 12v52h48c26.5 0 48 21.5 48 48v36z" fill="currentColor"/></svg>"#,
);
pub(crate) static CLOCK: Icon = Icon::svg(
    "clock",
    r#"<svg viewBox="0 0 512 512"><path d="M256 8c137 0 248 111 248 248s-111 248-248 248-248-111-248-248 111-248 248-248zM313.1 358.1c5.4 3.9 12.9 2.7 16.8-2.6l28.2-38.8c3.9-5.4 2.8-12.9-2.6-16.8l-63.5-46.2v-137.7c0-6.6-5.4-12-12-12h-48c-6.6 0-12 5.4-12 12v168.3c0 3.8 1.8 7.4 4.9 9.7z" fill="currentColor"/></svg>"#,
);

type MonthFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::M>;
type WeekdayFormatter = FixedCalendarDateTimeFormatter<Gregorian, fieldsets::E>;

thread_local! {
    static MONTH_FORMATTERS: RefCell<HashMap<String, MonthFormatter>> = RefCell::new(HashMap::new());
    static WEEKDAY_FORMATTERS: RefCell<HashMap<String, WeekdayFormatter>> = RefCell::new(HashMap::new());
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
    let now = Local::now();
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

/// Resolve a local wall-clock date/time using the current local offset as the
/// provisional guess, matching Luxon's `fromObject` fallback path. Editor
/// mutations use `resolve_local_wall_with_offset` with the mutated datetime's
/// own offset instead.
pub(crate) fn resolve_local_wall(date: NaiveDate, time: NaiveTime) -> Option<DateTime<Local>> {
    let provisional_offset = Local::now().offset().local_minus_utc();
    resolve_local_wall_with_offset(date, time, provisional_offset)
}

fn write_editor_datetime(edit: &mut TextEdit, dt: DateTime<Local>) {
    edit.replace_text(format_editor_datetime(dt));
}

pub(crate) fn set_editor_date<D: EditorDateTimeDraft>(
    draft: &mut D,
    field: EditorDateTimeField,
    date: NaiveDate,
) {
    let current = draft_local_datetime(draft, field);
    let time = current.time();
    let offset = current.offset().local_minus_utc();
    if let Some(instant) = resolve_local_wall_with_offset(date, time, offset) {
        write_editor_datetime(draft.datetime_text_mut(field), instant);
    }
}

pub(crate) fn shift_editor_datetime<D: EditorDateTimeDraft>(
    draft: &mut D,
    field: EditorDateTimeField,
    minutes: i64,
) {
    let current = draft_local_datetime(draft, field);
    let shifted_naive = current.naive_local() + Duration::minutes(minutes);
    let offset = current.offset().local_minus_utc();
    if let Some(instant) =
        resolve_local_wall_with_offset(shifted_naive.date(), shifted_naive.time(), offset)
    {
        write_editor_datetime(draft.datetime_text_mut(field), instant);
    }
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
pub(crate) enum EditorDateTimeAction {
    Toggle(EditorDateTimeField),
    ShiftMonth(i32),
    ChooseDate(EditorDateTimeField, NaiveDate),
    ShiftTime(EditorDateTimeField, i64),
}

pub(crate) fn close_picker(
    open: &mut Option<EditorDateTimeField>,
    calendar_month: &mut Option<NaiveDate>,
) {
    *open = None;
    *calendar_month = None;
}

pub(crate) fn apply_action<D: EditorDateTimeDraft>(
    draft: Option<&mut D>,
    open: &mut Option<EditorDateTimeField>,
    calendar_month: &mut Option<NaiveDate>,
    busy: bool,
    action: EditorDateTimeAction,
) {
    if busy {
        return;
    }
    match action {
        EditorDateTimeAction::Toggle(field) => {
            if *open == Some(field) {
                close_picker(open, calendar_month);
                return;
            }
            let month = draft
                .as_ref()
                .map(|draft| draft_local_datetime(*draft, field).date_naive())
                .unwrap_or_else(|| Local::now().date_naive());
            *calendar_month = month.with_day(1).or(Some(month));
            *open = Some(field);
        }
        EditorDateTimeAction::ShiftMonth(delta) => {
            if let Some(month) = *calendar_month {
                *calendar_month = Some(shift_month(month, delta));
            }
        }
        EditorDateTimeAction::ChooseDate(field, date) => {
            if let Some(draft) = draft {
                set_editor_date(draft, field, date);
            }
        }
        EditorDateTimeAction::ShiftTime(field, minutes) => {
            if let Some(draft) = draft {
                shift_editor_datetime(draft, field, minutes);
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
        .fill(if enabled { t.surface } else { t.surface_muted })
        .border(1.0, rgb(206, 212, 218))
        .child(
            text(label)
                .font(type_::small())
                .color(if enabled { t.text } else { t.text_muted }),
        );
    if enabled {
        button = button
            .focus_on_press()
            .press_on_return()
            .hover_fill(rgb(226, 230, 234))
            .on_press(on_press);
    }
    button
}

fn input_shell(child: El, width: f32, t: AwTheme) -> El {
    el().w(width)
        .h(31.0)
        .px(6.0)
        .center_y()
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb(206, 212, 218))
        .child(child)
}

/// One labeled editor endpoint row. The text field remains the draft's raw
/// local-offset RFC3339 value (the fallback for exact keyboard editing), while
/// the adjacent calendar button opens the accessible date/time chooser.
pub(crate) fn datetime_input_row(
    key_prefix: &str,
    label: &'static str,
    field: EditorDateTimeField,
    edit: &TextEdit,
    busy: bool,
    t: AwTheme,
    on_edit: impl Fn(&mut AppState) -> &mut TextEdit + 'static,
    action: impl Fn(&mut AppState, EditorDateTimeAction) + Copy + 'static,
) -> El {
    let field_name = field.name();
    let mut calendar_button = el()
        .key(format!("{key_prefix}-{field_name}-calendar"))
        .role("button")
        .label(format!("Choose {label} date"))
        .focusable(!busy)
        .cursor(if busy {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .w(31.0)
        .h(31.0)
        .center()
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb(206, 212, 218))
        .child(icon(&CALENDAR, 13.0).color(if busy { t.text_muted } else { rgb(52, 58, 64) }));
    if !busy {
        calendar_button = calendar_button
            .focus_on_press()
            .press_on_return()
            .hover_fill(t.surface_muted)
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                action(s, EditorDateTimeAction::Toggle(field));
            });
    }

    row()
        .w_full()
        .center_y()
        .py(2.0)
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
            row()
                .center_y()
                .gap(4.0)
                .child(input_shell(
                    text_input(edit, type_::body())
                        .key(format!("{key_prefix}-{field_name}"))
                        .label(label)
                        .single_line()
                        .color(t.text)
                        .read_only(busy)
                        .on_edit(on_edit),
                    296.0,
                    t,
                ))
                .child(calendar_button),
        )
}

/// Inline approximation of vue-datetime's date step plus time step: a keyboard
/// focusable calendar with month navigation, then explicit time adjustment
/// controls. Rune's segmented `DateTimeField` and wheel pickers have different
/// interaction and state ownership than upstream's two scrollable hour/minute
/// lists, so this helper keeps the editors' existing raw-text validation seam.
pub(crate) fn datetime_picker(
    key_prefix: &str,
    field: EditorDateTimeField,
    current: DateTime<Local>,
    month: NaiveDate,
    busy: bool,
    t: AwTheme,
    action: impl Fn(&mut AppState, EditorDateTimeAction) + Copy + 'static,
) -> El {
    let field_name = field.name();
    let selected_date = current.date_naive();
    let month = month.with_day(1).unwrap_or(month);

    let mut panel = col()
        .key(format!("{key_prefix}-{field_name}-picker"))
        .w(331.0)
        .ml(130.0)
        .mt(2.0)
        .mb(6.0)
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb(206, 212, 218));

    panel = panel.child(
        row()
            .w_full()
            .center_y()
            .px(6.0)
            .py(5.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], rgb(222, 226, 230))
            .child(picker_button(
                format!("{key_prefix}-{field_name}-prev-month"),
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
                .font(rune::tok::TextStyle::new(14.0, 700.0))
                .color(t.text),
            )
            .child(spacer())
            .child(picker_button(
                format!("{key_prefix}-{field_name}-next-month"),
                "›".into(),
                Some("Next month".into()),
                !busy,
                t,
                move |s, _tx| action(s, EditorDateTimeAction::ShiftMonth(1)),
            )),
    );

    // Luxon's weekdays are Monday-first, and the unset default locale makes
    // upstream's weekstart fallback Monday-first too. The browser Intl data is
    // matched here with ICU4X's standalone weekday names.
    let weekday_names = localized_weekday_names(&system_picker_locale());
    let mut weekdays = row().w_full().px(6.0).pt(4.0);
    for weekday in weekday_names {
        weekdays = weekdays.child(
            el().w(45.0)
                .center()
                .child(text(weekday).font(type_::small()).color(t.text_muted)),
        );
    }
    panel = panel.child(weekdays);

    let first_cell = calendar_first_cell(month);
    // vue-datetime pads only through the end of the current month: outside
    // cells are blank and disabled, not clickable adjacent-month choices.
    let week_count = calendar_week_count(month);
    for week in 0..week_count {
        let mut week_row = row().w_full().px(6.0).py(1.0);
        for weekday in 0..7 {
            let date = first_cell + Duration::days((week * 7 + weekday) as i64);
            let in_month = date.month() == month.month() && date.year() == month.year();
            let selected = in_month && date == selected_date;
            let enabled = !busy && in_month;
            let mut day = el().key(format!(
                "{key_prefix}-{field_name}-day-{}",
                date.format("%Y-%m-%d")
            ));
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
                .w(45.0)
                .h(28.0)
                .center()
                .radius(3.0)
                .fill(if selected { t.primary } else { t.surface })
                .child(
                    text(if in_month {
                        date.day().to_string()
                    } else {
                        String::new()
                    })
                    .font(type_::small())
                    .color(if selected { Color::WHITE } else { t.text }),
                );
            if enabled {
                day = day
                    .focus_on_press()
                    .press_on_return()
                    .hover_fill(if selected {
                        t.primary
                    } else {
                        rgb(226, 230, 234)
                    })
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        action(s, EditorDateTimeAction::ChooseDate(field, date));
                    });
            }
            week_row = week_row.child(day);
        }
        panel = panel.child(week_row);
    }

    let mut time_row = row()
        .w_full()
        .center_y()
        .gap(4.0)
        .px(8.0)
        .py(6.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], rgb(222, 226, 230))
        .child(icon(&CLOCK, 12.0).color(t.text_muted))
        .child(
            text(current.format("%H:%M:%S").to_string())
                .font(type_::label().mono())
                .color(t.text)
                .w(74.0),
        );
    for (label, minutes) in [("-1h", -60), ("-15m", -15), ("+15m", 15), ("+1h", 60)] {
        time_row = time_row.child(picker_button(
            format!("{key_prefix}-{field_name}-time-{label}"),
            label.to_string(),
            None,
            !busy,
            t,
            move |s, _tx| action(s, EditorDateTimeAction::ShiftTime(field, minutes)),
        ));
    }
    panel = panel.child(time_row);
    panel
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
    fn choosing_a_date_preserves_wall_time_and_the_other_endpoint() {
        let mut draft = draft();
        let before_end = draft.end.text.clone();
        let original_time = draft_local_datetime(&draft, EditorDateTimeField::Start).time();
        set_editor_date(
            &mut draft,
            EditorDateTimeField::Start,
            NaiveDate::from_ymd_opt(2024, 7, 20).unwrap(),
        );
        let changed = parse_editor_datetime(&draft.start.text)
            .expect("changed datetime")
            .with_timezone(&Local);
        assert_eq!(
            changed.date_naive(),
            NaiveDate::from_ymd_opt(2024, 7, 20).unwrap()
        );
        assert_eq!(changed.time(), original_time);
        assert_eq!(draft.end.text, before_end);
    }

    #[test]
    fn time_adjustment_can_cross_a_day_boundary() {
        let date = NaiveDate::from_ymd_opt(2024, 6, 15).unwrap();
        let base = resolve_local_wall(date, NaiveTime::from_hms_opt(23, 50, 0).unwrap())
            .expect("late-evening local time");
        let mut draft = draft();
        draft.start.replace_text(format_editor_datetime(base));
        shift_editor_datetime(&mut draft, EditorDateTimeField::Start, 15);
        let changed = parse_editor_datetime(&draft.start.text)
            .expect("changed datetime")
            .with_timezone(&Local);
        assert_eq!(changed.date_naive(), date + Duration::days(1));
        assert_eq!(changed.time(), NaiveTime::from_hms_opt(0, 5, 0).unwrap());
    }

    #[test]
    fn picker_toggle_uses_current_month_and_busy_actions_do_nothing() {
        let mut draft = draft();
        let mut open = None;
        let mut month = None;
        apply_action(
            Some(&mut draft),
            &mut open,
            &mut month,
            false,
            EditorDateTimeAction::Toggle(EditorDateTimeField::End),
        );
        assert_eq!(open, Some(EditorDateTimeField::End));
        let expected = draft_local_datetime(&draft, EditorDateTimeField::End).date_naive();
        assert_eq!(month, expected.with_day(1));

        let before = draft.start.text.clone();
        apply_action(
            Some(&mut draft),
            &mut open,
            &mut month,
            true,
            EditorDateTimeAction::ShiftTime(EditorDateTimeField::Start, 15),
        );
        assert_eq!(draft.start.text, before);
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
