use rune::tok::type_;
use rune::{Cx, El, text};

use crate::AppState;
use crate::shell::{page_card, page_title};
use crate::theme::AwTheme;

#[derive(Default)]
pub struct State {
    pub placeholder: (),
}

pub fn view(_s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    page_card("page-category_builder", t)
        .child(page_title("Category Builder", t))
        .child(
            text("This route is registered but its full upstream implementation is still being ported.")
                .font(type_::BODY)
                .color(t.text_muted)
                .mt(14.0),
        )
}
