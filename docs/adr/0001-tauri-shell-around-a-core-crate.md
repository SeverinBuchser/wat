# A thin Tauri shell around a core crate, and one plain HTML page

wat's window is one HTML/CSS/JS page (`ui/index.html`) with no build step and no framework, in a Tauri 2 shell. Tauri gives a small app (about 10 MB) with a menu bar icon, notifications and a native window on macOS and Linux, and HTML is what makes visual Questions possible (`"format": "html"`). Everything that decides something about Rounds, Answers, the Inbox, the agents' endpoint or self-update lives in `wat-core`, which has no Tauri dependency and is tested without a window. The `wat` crate only wires the core to Tauri: it shows what the core holds and sends every user action straight back to it.

## Considered Options

- **A native Rust UI, as akshually uses**: no web view to depend on, but HTML Questions would need a renderer of their own.
- **A web framework with a build step**: nicer components, but a toolchain and a build for one page of a few hundred lines.
- **Logic in the Tauri crate**: fewer crates, but every test would need Tauri to compile, and nothing would stop the window from deciding things.

## Consequences

- On Linux the binary needs WebKitGTK (`libwebkit2gtk-4.1`) and loads the AppIndicator library for the tray icon.
- A release must be built through the Tauri CLI (`tauri build`), which embeds `ui/` into the binary; a plain `cargo build` serves it as in development.
