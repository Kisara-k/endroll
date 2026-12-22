# endroll

Windows time tracker, countdown timers and activity record: a Rust tray recorder (screenshots, activity periods, countdowns), a Tauri 2 + React viewer, and a CLI/MCP server for agents.

## Commands
From the repository root.
- Install: `pnpm install`
- Run: `pnpm app:dev`
- Build: `pnpm build:all` (then refresh the root `.lnk`)
- Lint/format: `pnpm rust:fmt`, `pnpm rust:clippy`, `pnpm typecheck`
- Test: `pnpm rust:test`, `pnpm test`
- Verify: `pnpm verify`
- Release-build checks (open real windows; `countdown-check.ps1` does not): `scripts/*-check.ps1`, `cargo run -p end-recorder --example input_smoke`

## Rules
- Requirements only in `docs/SPEC.md`, design in `docs/ARCHITECTURE.md`, visual tokens in `docs/DESIGN.md`; link, don't restate.
- Key codes never leave the hook callback: only their class is sent on. Hook callbacks do no I/O.
- The CLI/MCP server gives agents no screenshots, and window titles only through `end_time::redact`. Franziska's connection (viewer, `link`) reads what the owner can see, screenshot files included, while her access switch is on.
- Tests and scripts set `ENDROLL_HOME` or pass a temporary path so they never touch real data; no test calls `open_default`.
- Meaningful change: follow `docs/DEVELOPMENT.md`. Over 3 substantive files: plan first.
- Done means the check ran; report command and result, labelled verified, reported, proposed or unknown.
- Commit locally without asking. With a remote, push finished, verified work (ordinary pushes only); force, delete or mirror pushes need approval.
- Record decisions in `docs/history/`. Update `docs/HANDOFF.md` before stopping; on resuming, read it and confirm `git status`.

## Read on demand
- `docs/README.md` maps every document.
