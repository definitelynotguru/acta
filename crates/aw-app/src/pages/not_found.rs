use crate::theme::awtype as type_;
use rune::{Cx, El, text};

use crate::AppState;
use crate::shell::{page_card, page_title};
use crate::theme::AwTheme;

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme, _path: &str) -> El {
    let locale = crate::effective_locale(s);
    page_card("page-not-found", t)
        .child(page_title(crate::i18n::tr(&locale, "notFound.title"), t))
        .child(
            text(crate::i18n::tr(&locale, "notFound.hint"))
                .font(type_::body())
                .color(t.text_muted)
                .mt(14.0),
        )
}
