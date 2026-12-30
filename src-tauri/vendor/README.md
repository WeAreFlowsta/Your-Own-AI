# Vendored crates

## tauri-utils 2.8.3

A copy of [tauri-utils 2.8.3](https://crates.io/crates/tauri-utils/2.8.3)
(Apache-2.0 OR MIT) with one change, in `src/platform/starting_binary.rs`.

Tauri finds the app's own file once, at start, and resolves it with
`canonicalize`. On Windows that needs the drive to be listed by the system's
mount manager. A drive can have a letter and open files as usual without being
listed (`mountvol D: /L` then says "The parameter is incorrect"), and there the
lookup fails with "cannot find the file". Everything that asks Tauri for the
app's file fails with it: the updater, a restart, the registration of the app's
links, `resource_dir` and `sidecar`.

The change: where that lookup fails on Windows and the file is there, the path
the system gives for the running program is used as it is.

- `Cargo.toml` points at this copy under `[patch.crates-io]`.
- A test in `src/updater.rs` fails if a Tauri update stops using it. Then: see
  whether the new version has this fixed, and take this copy out, or copy the
  new version here with the same change.
- `.github/workflows/windows-unlisted-drive.yml` runs an update on such a drive.
