#![forbid(unsafe_code)]

// This intentionally does not compile at the pinned Rune revision: there is
// no public `web_view`/embedded HTML element to construct. That missing API
// is the reproduction of the feature gap.
use rune::{AppSpec, Cx, El, col};

#[derive(Default)]
struct State;

fn view(_s: &State, _: &mut Cx<State>) -> El {
    col()
        .w_full()
        .h_full()
        .child(rune::web_view().w_full().h_full().url("http://127.0.0.1:5600/"))
}

fn main() {
    rune::run(AppSpec::new(
        "Rune embedded webview repro",
        (800.0, 600.0),
        State::default,
        view,
    ));
}
