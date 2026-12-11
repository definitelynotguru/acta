#![forbid(unsafe_code)]

// This intentionally does not compile at the pinned Rune revision: there is
// no public API that lays out shaped text along a curve/path. That missing
// API is the reproduction of the feature gap.
use rune::{AppSpec, Cx, El, col};

#[derive(Default)]
struct State;

fn view(_s: &State, _: &mut Cx<State>) -> El {
    col().w_full().h_full().child(
        rune::text_on_path("2026-12-10")
            .arc((160.0, 160.0), 120.0, -1.5708, 0.0)
            .size(13.0),
    )
}

fn main() {
    rune::run(AppSpec::new(
        "Rune text-on-path repro",
        (320.0, 320.0),
        State::default,
        view,
    ));
}
