use crate::theme::awtype as type_;
use rune::{Cx, El, text};

use crate::AppState;
use crate::shell::{page_card, page_title};
use crate::theme::AwTheme;

pub fn view(_s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme, path: &str) -> El {
    page_card("page-not-found", t)
        .child(page_title("Not Found", t))
        .child(
            text(format!("No ActivityWatch route exists for {path}"))
                .font(type_::BODY)
                .color(t.text_muted)
                .mt(14.0),
        )
}
