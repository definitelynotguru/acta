use rune::{Cx, El, Tx, col, row, text};

use crate::AppState;
use crate::Route;
use crate::theme::{AwTheme, awtype as type_};
use crate::ui;

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme, path: &str) -> El {
    let locale = crate::effective_locale(s);
    let title = crate::i18n::tr(&locale, "notFound.title");
    let hint = crate::i18n::tr(&locale, "notFound.hint");
    let requested = if path.trim().is_empty() { "/" } else { path };
    let overview = ui::button_primary(
        "not-found-overview",
        crate::i18n::tr(&locale, "home.overview.title"),
        t,
        |s: &mut AppState, _tx: &mut Tx| s.set_route(Route::Home),
    );
    let activity = ui::button_ghost(
        "not-found-activity",
        crate::i18n::tr(&locale, "nav.activity"),
        t,
        |s: &mut AppState, _tx: &mut Tx| {
            let host = s
                .core_ready()
                .and_then(|core| {
                    let mut hosts: Vec<&String> =
                        core.buckets.values().map(|b| &b.hostname).collect();
                    hosts.sort();
                    hosts.first().map(|h| (*h).clone())
                })
                .unwrap_or_else(|| "unknown".into());
            s.set_route(crate::activity_route(&host));
        },
    );
    let search = ui::button_ghost(
        "not-found-search",
        crate::i18n::tr(&locale, "nav.search"),
        t,
        |s: &mut AppState, _tx: &mut Tx| s.set_route(Route::Search),
    );
    let raw = ui::button_ghost(
        "not-found-data",
        crate::i18n::tr(&locale, "nav.rawData"),
        t,
        |s: &mut AppState, _tx: &mut Tx| s.set_route(Route::Buckets),
    );
    crate::shell::page_card("page-not-found", t)
        .gap(0.0)
        .child(ui::page_header(
            title,
            Some(hint.to_string()),
            rune::spacer(),
            t,
        ))
        .child(
            col()
                .w_full()
                .pt(28.0)
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(&locale, "notFound.requested"))
                        .font(type_::label())
                        .color(t.quiet),
                )
                .child(el_path(requested, t))
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(8.0)
                        .mt(14.0)
                        .child(overview)
                        .child(activity)
                        .child(search)
                        .child(raw),
                ),
        )
}

fn el_path(path: &str, t: AwTheme) -> El {
    rune::el()
        .px(10.0)
        .py(6.0)
        .radius(ui::RADIUS_CONTROL)
        .fill(t.surface_muted)
        .border(1.0, t.border_light)
        .child(
            text(path.to_string())
                .font(type_::mono_small())
                .color(t.text),
        )
}
