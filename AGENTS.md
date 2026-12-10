# activity-archive

Windows activity archive: an event-driven Rust tray recorder storing screenshots with SQLite metadata, and a Tauri 2 + React viewer.

## Commands
From the repository root.
- Install: `pnpm install`
- Run: `pnpm app:dev`
- Build: `pnpm build:all` (then refresh the root `.lnk`)
- Lint/format: `pnpm rust:fmt`, `pnpm rust:clippy`, `pnpm typecheck`
- Test: `pnpm rust:test`, `pnpm test`
- Verify: `pnpm verify`
- Release-build checks (open real windows): `scripts/*-check.ps1`, `cargo run -p aa-recorder --example input_smoke`

## Rules
- Requirements only in `docs/SPEC.md`, design in `docs/ARCHITECTURE.md`, visual tokens in `docs/DESIGN.md`; link, don't restate.
- Key codes never leave the hook callback: only their class is sent on. Hook callbacks do no I/O.
- Tests and scripts set `ACTIVITY_ARCHIVE_HOME` so they never touch the real archive.
- Meaningful change: follow `docs/DEVELOPMENT.md`. Over 3 substantive files: plan first.
- Done means the check ran; report command and result, labelled verified, reported, proposed or unknown.
- Commit locally without asking; never push unasked.
- Record decisions in `docs/history/`. Update `docs/HANDOFF.md` before stopping; on resuming, read it and confirm `git status`.

## Read on demand
- `docs/README.md` maps every document.
