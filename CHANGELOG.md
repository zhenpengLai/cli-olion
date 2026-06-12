# Changelog

All notable project changes should be recorded in this file.

This project follows Semantic Versioning where practical. Keep version fields in
the Rust crates, Tauri configs, and frontend package metadata aligned when making
a release.

## [Unreleased]

### Added

- Added project-level release maintenance guidance for keeping versions and
  update notes synchronized.
- Added explicit client modes for LAN server, LAN controlled terminal, and
  internet controlled terminal operation.
- Added a remote controller desktop mode for logging in and controlling other
  devices on the same account.
- Added an offline desktop mode, a mode selector dropdown, mode-specific
  settings dialog, and disconnect prompts for LAN and remote control sessions.
- Added documentation analyzing Codex CLI cursor and IME drift when rendered
  through xterm.js.
- Added README pending optimization note for the Codex CLI cursor and IME drift
  issue in xterm.js.

### Performance

- Split desktop and controller frontend vendor bundles so xterm, Tauri APIs,
  and React dependencies no longer inflate the main Vite JavaScript chunk.
- Changed LAN terminal output and history transport to WebSocket binary frames
  to avoid large JSON/base64 parsing between machines.
- Changed local terminal output and history replay to Tauri IPC channels with
  raw binary frames so large PTY payloads no longer pass through JSON events.
- Removed the legacy remote `session/output` base64 response path; remote
  history replay now uses binary terminal frames only.

### Fixed

- Fixed the tauri-client mode selector dropdown so its expanded options use the
  dark app theme instead of a white system background.
- Fixed tauri-client terminal stream cleanup paths to avoid stale local or LAN
  stream subscriptions after rapid session switches or LAN peer disconnects.
- Fixed tauri-client Windows debug PDB target-name collision by giving the
  Rust library target a distinct crate name.
- Fixed tauri-app Windows release PDB target-name collision by giving the Rust
  library target a distinct crate name.
