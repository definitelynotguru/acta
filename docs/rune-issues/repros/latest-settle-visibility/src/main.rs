#![forbid(unsafe_code)]

// This intentionally does not compile at the pinned Rune revision: `Latest`
// exposes no way to distinguish "no answer yet" from "an answer has landed but
// has not been taken and applied". That missing visibility is the reproduction
// of the headless-settle coordination gap.
use rune::{AppSpec, Cx, El, Latest, text};

struct State {
    answer: Latest<String>,
}

impl Default for State {
    fn default() -> Self {
        let answer = Latest::default();
        answer.request((), |_| "loaded".to_string());
        Self { answer }
    }
}

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    // Desired API: true after the worker lands an answer and before `take()`
    // consumes it. `is_pending()` is already false at that point, while taking
    // the value here would destroy the answer before poll can apply it.
    if s.answer.is_pending() || s.answer.has_untaken_answer() {
        text("Loading")
    } else {
        text("Loaded")
    }
}

fn main() {
    rune::run(AppSpec::new(
        "Rune Latest settle visibility repro",
        (320.0, 120.0),
        State::default,
        view,
    ));
}
