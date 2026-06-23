use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;

const STATUS_FILENAME: &str = "status";
const HOOKS_FILENAME: &str = "hooks.json";
const CODEXLIGHT_MARKER: &str = "CodexLight";
const OVERLAY_WIDTH: f64 = 360.0;
const OVERLAY_HEIGHT: f64 = 76.0;
const SCREEN_MARGIN: i32 = 24;
const TRAY_ID: &str = "codexlight-tray";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CodexState {
    Working,
    NeedsInput,
    Done,
    Idle,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum UiLanguage {
    Zh,
    En,
}

impl CodexState {
    fn from_str(value: &str) -> Self {
        match value {
            "working" => Self::Working,
            "needs_input" => Self::NeedsInput,
            "done" => Self::Done,
            _ => Self::Idle,
        }
    }

    pub fn as_status_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::NeedsInput => "needs_input",
            Self::Done => "done",
            Self::Idle => "idle",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::NeedsInput => "Needs Input",
            Self::Done => "Done",
            Self::Idle => "Idle",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusSnapshot {
    state: CodexState,
    display_state: CodexState,
    label: String,
    updated_at: Option<i64>,
    age_seconds: Option<i64>,
    raw: Option<String>,
    status_path: String,
    opacity: f64,
    timed_out: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SetupSnapshot {
    codex_home: String,
    config_path: String,
    hooks_path: String,
    status_path: String,
    hooks_file_exists: bool,
    codexlight_hooks_installed: bool,
    hooks_disabled: bool,
    hook_helper_path: String,
    status: StatusSnapshot,
    autostart_enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HookInstallResult {
    hooks_path: String,
    backup_path: Option<String>,
    installed_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HookUninstallResult {
    hooks_path: String,
    backup_path: Option<String>,
    removed_count: usize,
}

#[derive(Debug, Clone)]
struct RuntimeState {
    overlay_visible: bool,
    last_display_state: CodexState,
    last_snapshot: Option<StatusSnapshot>,
}

#[derive(Clone)]
struct AppState {
    runtime: Arc<Mutex<RuntimeState>>,
}

#[derive(Debug, Clone, Copy)]
struct HookRequirement {
    event: &'static str,
    state: CodexState,
}

const HOOK_REQUIREMENTS: &[HookRequirement] = &[
    HookRequirement {
        event: "SessionStart",
        state: CodexState::Working,
    },
    HookRequirement {
        event: "UserPromptSubmit",
        state: CodexState::Working,
    },
    HookRequirement {
        event: "PreToolUse",
        state: CodexState::Working,
    },
    HookRequirement {
        event: "PostToolUse",
        state: CodexState::Working,
    },
    HookRequirement {
        event: "PermissionRequest",
        state: CodexState::NeedsInput,
    },
    HookRequirement {
        event: "Stop",
        state: CodexState::Done,
    },
];

pub fn resolve_codex_home() -> PathBuf {
    if let Some(home) = env::var_os("CODEX_HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }

    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".codex")
}

pub fn write_status(state: CodexState) -> Result<PathBuf, String> {
    let codex_home = resolve_codex_home();
    fs::create_dir_all(&codex_home).map_err(|error| {
        format!(
            "Could not create Codex home at {}: {error}",
            codex_home.display()
        )
    })?;

    let status_path = codex_home.join(STATUS_FILENAME);
    let temp_path = codex_home.join("status.codexlight.tmp");
    let timestamp = unix_timestamp();
    let content = format!("{} {}\n", state.as_status_str(), timestamp);

    fs::write(&temp_path, content)
        .map_err(|error| format!("Could not write {}: {error}", temp_path.display()))?;
    if status_path.exists() {
        let _ = fs::remove_file(&status_path);
    }
    fs::rename(&temp_path, &status_path)
        .map_err(|error| format!("Could not move status file into place: {error}"))?;

    Ok(status_path)
}

#[tauri::command]
fn get_setup_snapshot(app: AppHandle) -> Result<SetupSnapshot, String> {
    setup_snapshot(&app)
}

#[tauri::command]
fn install_hooks(app: AppHandle) -> Result<HookInstallResult, String> {
    let result = install_codexlight_hooks(&app)?;
    emit_setup(&app);
    Ok(result)
}

#[tauri::command]
fn uninstall_hooks(app: AppHandle) -> Result<HookUninstallResult, String> {
    let result = uninstall_codexlight_hooks(&app)?;
    emit_setup(&app);
    Ok(result)
}

#[tauri::command]
fn open_codex_home(app: AppHandle) -> Result<(), String> {
    let codex_home = resolve_codex_home();
    fs::create_dir_all(&codex_home).map_err(|error| {
        format!(
            "Could not create Codex home at {}: {error}",
            codex_home.display()
        )
    })?;
    tauri_plugin_opener::open_path(codex_home.to_string_lossy().to_string(), None::<&str>)
        .map_err(|error| format!("Could not open Codex home: {error}"))?;
    emit_setup(&app);
    Ok(())
}

#[tauri::command]
fn set_overlay_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    set_overlay_visibility(&app, visible)?;
    emit_setup(&app);
    Ok(())
}

#[tauri::command]
fn show_settings(app: AppHandle) -> Result<(), String> {
    show_settings_window(&app)
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    let autostart = app.autolaunch();
    if enabled {
        autostart
            .enable()
            .map_err(|error| format!("Could not enable autostart: {error}"))?;
    } else {
        autostart
            .disable()
            .map_err(|error| format!("Could not disable autostart: {error}"))?;
    }
    emit_setup(&app);
    Ok(())
}

#[tauri::command]
fn write_test_status(app: AppHandle, state: CodexState) -> Result<(), String> {
    write_status(state)?;
    refresh_and_emit_status(&app, false);
    Ok(())
}

#[tauri::command]
fn set_language(app: AppHandle, language: UiLanguage) -> Result<(), String> {
    update_tray_menu(&app, language).map_err(|error| format!("Could not update tray menu: {error}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .manage(AppState {
            runtime: Arc::new(Mutex::new(RuntimeState {
                overlay_visible: true,
                last_display_state: CodexState::Idle,
                last_snapshot: None,
            })),
        })
        .invoke_handler(tauri::generate_handler![
            get_setup_snapshot,
            install_hooks,
            uninstall_hooks,
            open_codex_home,
            set_overlay_visible,
            show_settings,
            set_autostart,
            write_test_status,
            set_language
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            position_overlay(&handle);
            setup_tray(&handle)?;
            start_status_loop(&handle);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "settings" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Tauri application");
}

fn setup_snapshot(app: &AppHandle) -> Result<SetupSnapshot, String> {
    let codex_home = resolve_codex_home();
    let config_path = codex_home.join("config.toml");
    let hooks_path = codex_home.join(HOOKS_FILENAME);
    let status_path = codex_home.join(STATUS_FILENAME);
    let hooks_file_exists = hooks_path.exists();
    let hooks_value = read_hooks_root(&hooks_path).unwrap_or_else(|_| json!({ "hooks": {} }));
    let codexlight_hooks_installed = has_all_codexlight_hooks(&hooks_value);
    let hooks_disabled = hooks_disabled_in_config(&config_path);
    let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(false);

    Ok(SetupSnapshot {
        codex_home: path_string(&codex_home),
        config_path: path_string(&config_path),
        hooks_path: path_string(&hooks_path),
        status_path: path_string(&status_path),
        hooks_file_exists,
        codexlight_hooks_installed,
        hooks_disabled,
        hook_helper_path: path_string(&hook_helper_path(app)),
        status: read_status_snapshot(),
        autostart_enabled,
    })
}

fn read_status_snapshot() -> StatusSnapshot {
    let codex_home = resolve_codex_home();
    let status_path = codex_home.join(STATUS_FILENAME);
    let raw = fs::read_to_string(&status_path).ok();
    let trimmed = raw.as_deref().unwrap_or("").trim();
    let mut state = CodexState::Idle;
    let mut updated_at = None;

    if !trimmed.is_empty() {
        let mut parts = trimmed.split_whitespace();
        if let Some(raw_state) = parts.next() {
            state = CodexState::from_str(raw_state);
        }
        if let Some(raw_timestamp) = parts.next() {
            updated_at = raw_timestamp.parse::<i64>().ok();
        }
    }

    if updated_at.is_none() {
        updated_at = fs::metadata(&status_path)
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(system_time_to_unix);
    }

    let now = unix_timestamp();
    let age_seconds = updated_at.map(|timestamp| (now - timestamp).max(0));
    let (display_state, timed_out) = display_state(state, age_seconds);
    let opacity = overlay_opacity(display_state, age_seconds);

    StatusSnapshot {
        state,
        display_state,
        label: display_state.label().to_string(),
        updated_at,
        age_seconds,
        raw: raw.map(|value| value.trim().to_string()),
        status_path: path_string(&status_path),
        opacity,
        timed_out,
    }
}

fn display_state(state: CodexState, age_seconds: Option<i64>) -> (CodexState, bool) {
    let Some(age) = age_seconds else {
        return if state == CodexState::Idle {
            (CodexState::Idle, false)
        } else {
            (CodexState::Working, false)
        };
    };

    match state {
        CodexState::Working => {
            if age <= 300 {
                (CodexState::Working, false)
            } else {
                (CodexState::Idle, true)
            }
        }
        CodexState::NeedsInput => {
            if age <= 600 {
                (CodexState::NeedsInput, false)
            } else {
                (CodexState::Idle, true)
            }
        }
        CodexState::Done => {
            if age <= 60 {
                (CodexState::Done, false)
            } else {
                (CodexState::Idle, true)
            }
        }
        CodexState::Idle => (CodexState::Idle, false),
    }
}

fn overlay_opacity(display_state: CodexState, age_seconds: Option<i64>) -> f64 {
    if display_state != CodexState::Idle {
        return 1.0;
    }

    let Some(age) = age_seconds else {
        return 1.0;
    };

    if age <= 60 {
        1.0
    } else {
        let progress = ((age - 60) as f64 / 8.0).clamp(0.0, 1.0);
        1.0 - progress
    }
}

fn start_status_loop(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || loop {
        refresh_and_emit_status(&app, true);
        thread::sleep(Duration::from_secs(1));
    });
}

fn refresh_and_emit_status(app: &AppHandle, allow_sound: bool) {
    let snapshot = read_status_snapshot();
    let mut should_play_sound = false;
    let mut should_show_overlay = false;
    let mut should_hide_overlay = false;

    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut runtime) = state.runtime.lock() {
            let changed = snapshot.display_state != runtime.last_display_state;
            let timeout_idle = snapshot.display_state == CodexState::Idle && snapshot.timed_out;
            should_play_sound = allow_sound
                && changed
                && !timeout_idle
                && matches!(
                    snapshot.display_state,
                    CodexState::NeedsInput | CodexState::Done
                );
            runtime.last_display_state = snapshot.display_state;
            runtime.last_snapshot = Some(snapshot.clone());
            should_show_overlay =
                runtime.overlay_visible && snapshot.opacity > 0.001 && setup_is_ready(app);
            should_hide_overlay = !should_show_overlay;
        }
    }

    let _ = app.emit("status://changed", &snapshot);
    emit_setup(app);

    if should_play_sound {
        play_windows_sound();
    }

    if should_show_overlay {
        if let Some(overlay) = app.get_webview_window("overlay") {
            let _ = overlay.show();
        }
    } else if should_hide_overlay {
        if let Some(overlay) = app.get_webview_window("overlay") {
            let _ = overlay.hide();
        }
    }
}

fn setup_is_ready(app: &AppHandle) -> bool {
    setup_snapshot(app)
        .map(|setup| setup.codexlight_hooks_installed && !setup.hooks_disabled)
        .unwrap_or(false)
}

fn emit_setup(app: &AppHandle) {
    if let Ok(snapshot) = setup_snapshot(app) {
        let _ = app.emit("setup://changed", snapshot);
    }
}

fn install_codexlight_hooks(app: &AppHandle) -> Result<HookInstallResult, String> {
    let codex_home = resolve_codex_home();
    fs::create_dir_all(&codex_home).map_err(|error| {
        format!(
            "Could not create Codex home at {}: {error}",
            codex_home.display()
        )
    })?;

    let hooks_path = codex_home.join(HOOKS_FILENAME);
    let backup_path = backup_file(&hooks_path)?;
    let mut root = read_hooks_root(&hooks_path).unwrap_or_else(|_| json!({}));

    if !root.is_object() {
        root = json!({});
    }
    if root.get("hooks").and_then(Value::as_object).is_none() {
        root["hooks"] = json!({});
    }

    let helper_path = install_stable_hook_helper(app)?;
    remove_codexlight_entries(&mut root);
    let mut installed_count = 0;
    for requirement in HOOK_REQUIREMENTS {
        if install_hook_entry(&mut root, *requirement, &helper_path) {
            installed_count += 1;
        }
    }

    write_pretty_json(&hooks_path, &root)?;
    Ok(HookInstallResult {
        hooks_path: path_string(&hooks_path),
        backup_path: backup_path.map(|path| path_string(&path)),
        installed_count,
    })
}

fn uninstall_codexlight_hooks(app: &AppHandle) -> Result<HookUninstallResult, String> {
    let codex_home = resolve_codex_home();
    let hooks_path = codex_home.join(HOOKS_FILENAME);
    let backup_path = backup_file(&hooks_path)?;
    let mut root = read_hooks_root(&hooks_path)?;
    let mut removed_count = 0;

    if let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        for requirement in HOOK_REQUIREMENTS {
            if let Some(entries) = hooks
                .get_mut(requirement.event)
                .and_then(Value::as_array_mut)
            {
                let before = entries.len();
                entries.retain(|entry| !entry_is_codexlight(entry));
                removed_count += before.saturating_sub(entries.len());
            }
        }
    }

    write_pretty_json(&hooks_path, &root)?;
    emit_setup(app);
    Ok(HookUninstallResult {
        hooks_path: path_string(&hooks_path),
        backup_path: backup_path.map(|path| path_string(&path)),
        removed_count,
    })
}

fn install_hook_entry(root: &mut Value, requirement: HookRequirement, helper_path: &Path) -> bool {
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else {
        return false;
    };

    let event_entries = hooks
        .entry(requirement.event.to_string())
        .or_insert_with(|| json!([]));

    if !event_entries.is_array() {
        *event_entries = json!([]);
    }

    let Some(entries) = event_entries.as_array_mut() else {
        return false;
    };

    let already_configured = entries
        .iter()
        .any(|entry| entry_has_codexlight_state(entry, requirement.state));

    if already_configured {
        return false;
    }

    let command = windows_hook_command(helper_path, requirement.state);

    entries.push(json!({
        "hooks": [
            {
                "type": "command",
                "command": command,
                "commandWindows": command,
                "statusMessage": format!("{} status update", CODEXLIGHT_MARKER),
                "timeout": 10
            }
        ]
    }));

    true
}

fn has_all_codexlight_hooks(root: &Value) -> bool {
    HOOK_REQUIREMENTS.iter().all(|requirement| {
        root.get("hooks")
            .and_then(Value::as_object)
            .and_then(|hooks| hooks.get(requirement.event))
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .any(|entry| entry_has_codexlight_state(entry, requirement.state))
            })
            .unwrap_or(false)
    })
}

fn remove_codexlight_entries(root: &mut Value) -> usize {
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else {
        return 0;
    };

    let mut removed_count = 0;
    for entries in hooks.values_mut() {
        if let Some(entries) = entries.as_array_mut() {
            let before = entries.len();
            entries.retain(|entry| !entry_is_codexlight(entry));
            removed_count += before.saturating_sub(entries.len());
        }
    }
    removed_count
}

fn windows_hook_command(helper_path: &Path, state: CodexState) -> String {
    let path = helper_path.to_string_lossy().replace('\'', "''");
    format!(
        "powershell.exe -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -Command \"& '{}' '{}'\"",
        path,
        state.as_status_str()
    )
}

fn entry_has_codexlight_state(entry: &Value, state: CodexState) -> bool {
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .map(|hooks| {
            hooks.iter().any(|hook| {
                let command_windows = hook
                    .get("commandWindows")
                    .or_else(|| hook.get("command_windows"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let command = hook.get("command").and_then(Value::as_str).unwrap_or("");
                (command_windows.contains(CODEXLIGHT_MARKER)
                    || command_windows.contains("codexlight-hook")
                    || command.contains("codexlight-hook"))
                    && (command_windows.contains(state.as_status_str())
                        || command.contains(state.as_status_str()))
            })
        })
        .unwrap_or(false)
}

fn entry_is_codexlight(entry: &Value) -> bool {
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .map(|hooks| {
            hooks.iter().any(|hook| {
                let command_windows = hook
                    .get("commandWindows")
                    .or_else(|| hook.get("command_windows"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let command = hook.get("command").and_then(Value::as_str).unwrap_or("");
                let status = hook
                    .get("statusMessage")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                command_windows.contains(CODEXLIGHT_MARKER)
                    || command_windows.contains("codexlight-hook")
                    || command.contains("codexlight-hook")
                    || status.contains(CODEXLIGHT_MARKER)
            })
        })
        .unwrap_or(false)
}

fn read_hooks_root(path: &Path) -> Result<Value, String> {
    if !path.exists() {
        return Ok(json!({ "hooks": {} }));
    }
    let content =
        fs::read_to_string(path).map_err(|error| format!("Could not read hooks.json: {error}"))?;
    serde_json::from_str(&content).map_err(|error| format!("hooks.json is not valid JSON: {error}"))
}

fn write_pretty_json(path: &Path, value: &Value) -> Result<(), String> {
    let content = serde_json::to_string_pretty(value)
        .map_err(|error| format!("Could not serialize hooks.json: {error}"))?;
    fs::write(path, format!("{content}\n"))
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

fn backup_file(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let timestamp = Local::now().format("%Y%m%d-%H%M%S");
    let backup_path = parent.join(format!("hooks.codexlight-backup-{timestamp}.json"));
    fs::copy(path, &backup_path)
        .map_err(|error| format!("Could not back up {}: {error}", path.display()))?;
    Ok(Some(backup_path))
}

fn hooks_disabled_in_config(path: &Path) -> bool {
    let Ok(content) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(value) = content.parse::<toml::Value>() else {
        return false;
    };

    value
        .get("features")
        .and_then(|features| features.get("hooks"))
        .and_then(|hooks| hooks.as_bool())
        == Some(false)
}

fn hook_helper_path(app: &AppHandle) -> PathBuf {
    let stable_path = stable_hook_helper_path();
    if stable_path.exists() {
        return stable_path;
    }

    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sidecar = dir.join("codexlight-hook.exe");
            if sidecar.exists() {
                return sidecar;
            }
            return dir.join("codexlight-hook.exe");
        }
    }

    app.path()
        .resource_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("codexlight-hook.exe")
}

fn stable_hook_helper_path() -> PathBuf {
    resolve_codex_home()
        .join("CodexLight")
        .join("CodexLightHook.exe")
}

fn install_stable_hook_helper(app: &AppHandle) -> Result<PathBuf, String> {
    let target = stable_hook_helper_path();
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create helper directory: {error}"))?;
    }

    let current_exe = env::current_exe()
        .map_err(|error| format!("Could not resolve current executable: {error}"))?;

    let sidecar = app
        .path()
        .resolve("codexlight-hook.exe", tauri::path::BaseDirectory::Resource)
        .ok()
        .filter(|path| path.exists())
        .or_else(|| {
            current_exe
                .parent()
                .map(|dir| dir.join("codexlight-hook.exe"))
                .filter(|path| path.exists())
        });

    let source = sidecar.unwrap_or(current_exe);
    fs::copy(&source, &target).map_err(|error| {
        format!(
            "Could not install hook helper from {} to {}: {error}",
            source.display(),
            target.display()
        )
    })?;

    Ok(target)
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = tray_menu(app, UiLanguage::Zh)?;
    let icon = Image::from_bytes(include_bytes!("../icons/32x32.png"))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("CodexLight")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "settings" => {
                let _ = show_settings_window(app);
            }
            "toggle_overlay" => {
                let visible = app
                    .state::<AppState>()
                    .runtime
                    .lock()
                    .map(|runtime| !runtime.overlay_visible)
                    .unwrap_or(true);
                let _ = set_overlay_visibility(app, visible);
            }
            "install_hooks" => {
                let _ = install_codexlight_hooks(app);
                emit_setup(app);
            }
            "toggle_autostart" => {
                let autostart = app.autolaunch();
                let enabled = autostart.is_enabled().unwrap_or(false);
                if enabled {
                    let _ = autostart.disable();
                } else {
                    let _ = autostart.enable();
                }
                emit_setup(app);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = show_settings_window(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

fn tray_menu(app: &AppHandle, language: UiLanguage) -> tauri::Result<Menu<tauri::Wry>> {
    let labels = tray_labels(language);
    let open_settings =
        MenuItem::with_id(app, "settings", labels.open_settings, true, None::<&str>)?;
    let toggle_overlay = MenuItem::with_id(
        app,
        "toggle_overlay",
        labels.toggle_overlay,
        true,
        None::<&str>,
    )?;
    let install_hooks = MenuItem::with_id(
        app,
        "install_hooks",
        labels.install_hooks,
        true,
        None::<&str>,
    )?;
    let toggle_autostart = MenuItem::with_id(
        app,
        "toggle_autostart",
        labels.toggle_autostart,
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", labels.quit, true, None::<&str>)?;
    Menu::with_items(
        app,
        &[
            &open_settings,
            &toggle_overlay,
            &install_hooks,
            &toggle_autostart,
            &quit,
        ],
    )
}

fn update_tray_menu(app: &AppHandle, language: UiLanguage) -> tauri::Result<()> {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_menu(Some(tray_menu(app, language)?))?;
    }
    Ok(())
}

struct TrayLabels {
    open_settings: &'static str,
    toggle_overlay: &'static str,
    install_hooks: &'static str,
    toggle_autostart: &'static str,
    quit: &'static str,
}

fn tray_labels(language: UiLanguage) -> TrayLabels {
    match language {
        UiLanguage::Zh => TrayLabels {
            open_settings: "打开设置",
            toggle_overlay: "显示 / 隐藏悬浮窗",
            install_hooks: "安装 / 修复钩子",
            toggle_autostart: "切换开机启动",
            quit: "退出 CodexLight",
        },
        UiLanguage::En => TrayLabels {
            open_settings: "Open Settings",
            toggle_overlay: "Show / Hide Overlay",
            install_hooks: "Install / Repair Hooks",
            toggle_autostart: "Toggle Autostart",
            quit: "Quit CodexLight",
        },
    }
}

fn show_settings_window(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("settings") {
        window
            .show()
            .map_err(|error| format!("Could not show settings: {error}"))?;
        window
            .set_focus()
            .map_err(|error| format!("Could not focus settings: {error}"))?;
        emit_setup(app);
        Ok(())
    } else {
        Err("Settings window is not available".to_string())
    }
}

fn set_overlay_visibility(app: &AppHandle, visible: bool) -> Result<(), String> {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut runtime) = state.runtime.lock() {
            runtime.overlay_visible = visible;
        }
    }

    let Some(overlay) = app.get_webview_window("overlay") else {
        return Err("Overlay window is not available".to_string());
    };

    if visible {
        position_overlay(app);
        overlay
            .show()
            .map_err(|error| format!("Could not show overlay: {error}"))?;
    } else {
        overlay
            .hide()
            .map_err(|error| format!("Could not hide overlay: {error}"))?;
    }
    Ok(())
}

fn position_overlay(app: &AppHandle) {
    let Some(overlay) = app.get_webview_window("overlay") else {
        return;
    };

    let _ = overlay.set_size(LogicalSize::new(OVERLAY_WIDTH, OVERLAY_HEIGHT));
    let monitor = overlay
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| overlay.primary_monitor().ok().flatten());

    if let Some(monitor) = monitor {
        let size = monitor.size();
        let position = monitor.position();
        let scale = monitor.scale_factor();
        let overlay_width = (OVERLAY_WIDTH * scale).round() as i32;
        let x = position.x + size.width as i32 - overlay_width - SCREEN_MARGIN;
        let y = position.y + SCREEN_MARGIN;
        let _ = overlay.set_position(PhysicalPosition::new(x, y));
    }
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn system_time_to_unix(time: SystemTime) -> Option<i64> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_secs() as i64)
}

#[cfg(target_os = "windows")]
fn play_windows_sound() {
    unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0xFFFFFFFF);
    }
}

#[cfg(not(target_os = "windows"))]
fn play_windows_sound() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_states() {
        assert_eq!(CodexState::from_str("working"), CodexState::Working);
        assert_eq!(CodexState::from_str("needs_input"), CodexState::NeedsInput);
        assert_eq!(CodexState::from_str("done"), CodexState::Done);
        assert_eq!(CodexState::from_str("surprise"), CodexState::Idle);
    }

    #[test]
    fn display_state_times_out() {
        assert_eq!(
            display_state(CodexState::Working, Some(301)),
            (CodexState::Idle, true)
        );
        assert_eq!(
            display_state(CodexState::NeedsInput, Some(600)),
            (CodexState::NeedsInput, false)
        );
        assert_eq!(
            display_state(CodexState::Done, Some(61)),
            (CodexState::Idle, true)
        );
    }

    #[test]
    fn installs_hook_entries_without_duplicates() {
        let mut root = json!({ "hooks": {} });
        let helper = PathBuf::from(r"C:\Users\me\.codex\CodexLight\CodexLightHook.exe");

        assert!(install_hook_entry(&mut root, HOOK_REQUIREMENTS[0], &helper));
        assert!(!install_hook_entry(
            &mut root,
            HOOK_REQUIREMENTS[0],
            &helper
        ));
    }

    #[test]
    fn repair_removes_existing_codexlight_entries() {
        let mut root = json!({
            "hooks": {
                "SessionStart": [
                    {
                        "hooks": [
                            {
                                "type": "command",
                                "command": "codexlight-hook working",
                                "commandWindows": "\"C:\\Users\\me\\.codex\\CodexLight\\CodexLightHook.exe\" working",
                                "statusMessage": "CodexLight updates CodexLight"
                            }
                        ]
                    },
                    {
                        "hooks": [
                            {
                                "type": "command",
                                "command": "echo keep me"
                            }
                        ]
                    }
                ]
            }
        });

        assert_eq!(remove_codexlight_entries(&mut root), 1);
        let remaining = root["hooks"]["SessionStart"].as_array().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(
            remaining[0]["hooks"][0]["command"].as_str().unwrap(),
            "echo keep me"
        );
    }

    #[test]
    fn windows_hook_command_uses_absolute_helper_path() {
        let helper = PathBuf::from(r"C:\Users\me\.codex\CodexLight\CodexLightHook.exe");
        let command = windows_hook_command(&helper, CodexState::NeedsInput);

        assert!(command.contains("powershell.exe"));
        assert!(command.contains(r"C:\Users\me\.codex\CodexLight\CodexLightHook.exe"));
        assert!(command.contains("needs_input"));
        assert!(!command.contains("codexlight-hook needs_input"));
    }
}
