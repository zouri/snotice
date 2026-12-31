# SNotice

Desktop notification service for macOS, Windows and Linux (X11 and Wayland).
Read docs/architecture.md before changing process boundaries and docs/platforms.md before changing desktop support.

- Keep HTTP, configuration, logs, tray and overlays in the resident parent.
- Never start a second HTTP listener or tray in the settings child. Use src/panel.rs for IPC.
- Keep AppKit and overlay lifecycle on the main thread. Never enable login items in tests.
- Keep OS bindings under src/platform and portable rules in snotice-core. Use Desktop for session capabilities, not OS checks in UI code. Preserve unavailable effects and media IDs when loading settings.
- Keep Cargo.lock tracked. Use the pinned toolchain, cargo fmt --all --check, cargo test --locked --workspace and cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings.
- Package on the native host: sh package.sh (macOS with Xcode, Linux with Debian tools) or pwsh -File packaging/windows.ps1 (Windows x64 MSVC).
