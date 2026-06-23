use codexlight_lib::{write_status, CodexState};

fn main() {
    let state = std::env::args()
        .nth(1)
        .as_deref()
        .map(parse_state)
        .unwrap_or(CodexState::Working);

    if let Err(error) = write_status(state) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn parse_state(value: &str) -> CodexState {
    match value {
        "working" => CodexState::Working,
        "needs_input" => CodexState::NeedsInput,
        "done" => CodexState::Done,
        _ => CodexState::Idle,
    }
}
