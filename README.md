# Backup Manager

A small macOS desktop app (Tauri 2 + React) that backs up project folders to a destination
you choose. It runs as a regular Dock app; closing the window keeps it running in the Dock.
Each project has ignore rules (e.g. a Rust, Node or custom template), an optional schedule,
and a run history. Backups are incremental (size + mtime) and never
delete files from the destination.

## Requirements

- Rust (stable) and Cargo
- Node.js and npm
- Xcode Command Line Tools (`xcode-select --install`)
- Tauri CLI 2 (`cargo install tauri-cli --version "^2"`)

Install frontend dependencies once: `npm --prefix ui ci`

## Development

```sh
cargo tauri dev
```

Tests and checks:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
npm --prefix ui test
npm --prefix ui run build
```

## Build

```sh
cargo tauri build
```

Output (unsigned, bundle id `local.backupmanager`):

- `target/release/bundle/macos/Backup Manager.app`
- `target/release/bundle/dmg/Backup Manager_0.1.0_aarch64.dmg`

## Data locations

- Config: `~/Library/Application Support/BackupManager/config.json`
- History: `~/Library/Application Support/BackupManager/history.jsonl`
  (trimmed to the latest 500 runs)
- Each backed-up destination also gets a `.backupmanager.json` marker file.

## macOS permissions

You may need to grant macOS file-access prompts for Desktop, Documents and removable
volumes, or give the app Full Disk Access if your sources live in protected locations.

## Manual smoke test

Use a temp project folder containing a `target/` directory.

- [ ] 1. Add project (Rust template); Preview shows `target` ignored. Save: destination has `.backupmanager.json`.
- [ ] 2. Run now: files copied, `target/` absent in backup, row shows a check mark.
- [ ] 3. Modify one file, Run now: files copied = 1.
- [ ] 4. Delete a source file, Run now: file still in backup.
- [ ] 5. Set schedule every 1 min; close window; wait ~90 s: last-run time updates (app still in Dock).
- [ ] 6. Point destination at an unmounted volume (or rename the destination folder): run fails, row shows "Backup drive not connected", macOS notification appears, no folder created.
- [ ] 7. Cmd+Q during a long run: app quits; history shows Cancelled.
- [ ] 8. Relaunch: projects and history persist.
