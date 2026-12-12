use crate::theme::awtype as type_;
use rune::{Cx, El, text};

use crate::AppState;
use crate::shell::{page_card, page_title};
use crate::theme::AwTheme;

#[derive(Default)]
pub struct State {
    pub placeholder: (),
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    page_card("page-dev", t)
        .gap(8.0)
        .child(page_title(crate::i18n::tr(&locale, "ui.dev.title"), t))
        .child(
            text(crate::i18n::tr(&locale, "ui.dev.intro"))
                .font(type_::body())
                .color(t.text),
        )
        .child(
            text(crate::i18n::tr(&locale, "ui.dev.empty"))
                .font(type_::body())
                .color(t.text)
                .mt(8.0),
        )
}
