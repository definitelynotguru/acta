#![forbid(unsafe_code)]

use rune::{AppSpec, Color, Cx, El, col, el, text};

#[derive(Default)]
struct State;

fn view(_s: &State, _: &mut Cx<State>) -> El {
    col()
        .w_full()
        .h_full()
        .center()
        .gap(12.0)
        .child(text("Resize the window: the white marker should remain at 37.5% of the track."))
        .child(
            col()
                .w_full()
                .max_w(640.0)
                .h(40.0)
                .fill(Color::BLACK)
                .child(
                    // Desired API: place at 37.5% of the parent's width.
                    // Available API: only logical pixels, correct for exactly one width.
                    el()
                        .absolute(240.0, 0.0)
                        .size(2.0, 40.0)
                        .fill(Color::WHITE),
                ),
        )
}

fn main() {
    rune::run(AppSpec::new(
        "Rune proportional positioning repro",
        (720.0, 160.0),
        State::default,
        view,
    ));
}
