// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let mut args = std::env::args().skip(1);
    if let Some(first) = args.next() {
        let is_copied_hook = std::env::current_exe()
            .ok()
            .and_then(|path| {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().to_string())
            })
            .map(|stem| stem.eq_ignore_ascii_case("CodexLightHook"))
            .unwrap_or(false);

        if first == "--codexlight-hook" {
            let state = args.next().unwrap_or_else(|| "working".to_string());
            run_hook(&state);
            return;
        }

        if is_copied_hook {
            run_hook(&first);
            return;
        }
    }

    codexlight_lib::run()
}

fn run_hook(state: &str) {
    let state = match state {
        "working" => codexlight_lib::CodexState::Working,
        "needs_input" => codexlight_lib::CodexState::NeedsInput,
        "done" => codexlight_lib::CodexState::Done,
        _ => codexlight_lib::CodexState::Idle,
    };

    if let Err(error) = codexlight_lib::write_status(state) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
