# CodexLight

CodexLight is a Windows-native Tauri app that keeps a small floating overlay in sync with Codex activity.

It installs user-level Codex hooks into `%CODEX_HOME%\hooks.json`, writes status updates to `%CODEX_HOME%\status`, and shows a compact always-on-top overlay for:

- `Working`
- `Needs Input`
- `Done`
- `Idle`

## Development

```powershell
pnpm install
pnpm tauri dev
```

## Verification

```powershell
pnpm typecheck
pnpm build
cd src-tauri
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

## Build

```powershell
pnpm tauri build
```

The Windows installer is written to:

```text
src-tauri\target\release\bundle\nsis\
```

After installing hooks from the settings window, run `/hooks` inside Codex and trust the CodexLight command hooks.
