use crate::theme::awtype as type_;
use rune::{Cx, El, text};

use crate::AppState;
use crate::shell::{page_card, page_title};
use crate::theme::AwTheme;

#[derive(Default)]
pub struct State {
    pub placeholder: (),
}

pub fn view(_s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    page_card("page-dev", t)
        .gap(8.0)
        .child(page_title("Developer zone", t))
        .child(
            text("Just some tools to aid in development and debugging.")
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            text("Nothing to see here right now...")
                .font(type_::BODY)
                .color(t.text)
                .mt(8.0),
        )
}
