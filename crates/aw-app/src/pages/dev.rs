use rune::{Cx, El};

use crate::AppState;
use crate::theme::AwTheme;
use crate::ui;

#[derive(Default)]
pub struct State {
    pub placeholder: (),
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let title = crate::i18n::tr(&locale, "ui.dev.title");
    let intro = crate::i18n::tr(&locale, "ui.dev.intro");
    crate::shell::page_card("page-dev", t)
        .gap(0.0)
        .child(ui::page_header(
            title,
            Some(intro.to_string()),
            rune::spacer(),
            t,
        ))
        .child(ui::empty_state(
            "dev-empty",
            crate::i18n::tr(&locale, "ui.dev.empty"),
            None,
            t,
        ))
}
