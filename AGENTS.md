@/Users/sun/.codex/RTK.md

# SNotice

macOS menu bar app. Rust 2024 with GPUI, Swift and Objective-C. Read docs/architecture.md before changing process boundaries.

- Keep HTTP, configuration, logs, tray and overlays in the resident parent.
- Never start a second HTTP listener or tray in the settings child. Use src/panel.rs for IPC.
- Keep AppKit and overlay lifecycle on the main thread. Do not enable login items in tests.
- Keep Cargo.lock tracked. Use cargo fmt, cargo test --locked and cargo clippy --locked --all-targets --no-deps as appropriate.
- Build the macOS application with sh package.sh. Release packaging requires Xcode and the macOS SDK.
