#![forbid(unsafe_code)]

// This intentionally does not compile at the pinned Rune revision: there is
// no public app-local text/root-font scale independent of page zoom. That
// missing API is the reproduction of the feature gap.
use rune::{AppSpec, Cx, El, col, text};

#[derive(Default)]
struct State;

fn view(_s: &State, cx: &mut Cx<State>) -> El {
    // Desired semantics: glyphs and rem-like text metrics scale to 125%, while
    // explicitly fixed point widths, borders, icons, viewport breakpoints and
    // other layout dimensions do not. `Cx::zoom(1.25)` is instead browser-like
    // page zoom and scales the entire layout/viewport.
    cx.text_scale(1.25);
    col().w(300.0).h(80.0).child(text("Root text scale repro"))
}

fn main() {
    rune::run(AppSpec::new(
        "Rune root text scale repro",
        (320.0, 120.0),
        State::default,
        view,
    ));
}
