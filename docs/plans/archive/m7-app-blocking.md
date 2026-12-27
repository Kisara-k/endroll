---
status: done
milestone: M7
updated: 2026-12-27
---

# M7: application blocking

Covers S15, R66 to R70 and R79 for applications, N11 and AC40 to AC42 of [../SPEC.md](../../SPEC.md). Builds on
[M6](m6-focus-sessions.md). Research: [../directions/app-and-website-blocking.md](../../directions/app-and-website-blocking.md).

## Settled decisions
- Owner: close right after the start by default, else ask the user; ask before closing what is already
  open.
- Agent, the rest. **"Opened" means the program started after the block became active** (its process's start
  time against the time of the session's start, resume or list change). An older one is asked about once
  when its window comes to the front, and minimized until answered. "Kept" applications and exceptions
  are saved as session events, so a restart of the recorder asks nothing twice.
- **Only the events "came to the front" and "restored"** are used. Rejected: watching every window that
  appears (fires for every control of every program). A blocked window in the background disturbs nobody
  until it comes forward.
- **Close request: the system command of the close button**, posted, once per window. Rejected: ending the
  process (unsaved work), Restart Manager (tells programs the computer shuts down).
- **Three tries, then ask.** No endless fight with a program that restores itself.
- **An answer "not now" keeps the application open but minimized**; each row also has "Allow this session".

## Design
| Component | Responsibility | Location |
|---|---|---|
| `end_time::lists` | Lists and entries, first list "Distractions" | `crates/time/src/lists.rs` |
| `block::Policy` | Pure: is this application or site allowed now (list, exceptions, always allowed, later limits) | `crates/core/src/block.rs`, also used for sites in M8 |
| `block::Blocker` | Pure state per application: opened, kept, closing, minimized, refused, allowed until | `crates/recorder/src/focus/blocker.rs` |
| `windows` | Listing windows as the taskbar shows them, identity, close, minimize, is a question open | `crates/recorder/src/windows.rs` (the only new Win32 code) |

Database step: `block_lists(id, name, mode block|allow, created_by, updated_ts)`,
`block_items(id, list_id, kind app|site, pattern, action close|minimize)`. History target `block_list` (with
its items). Lists are no settings, so both agent interfaces can change them (R64).

Flow: the foreground callback sends the window handle to the focus thread only while a flag says that a list
is active (N5, N11). The focus thread reads the identity, asks `Policy`, then `Blocker` returns commands:
`Close`, `Minimize`, `Prompt`, `Check{at}`. Commands to windows go out before anything is written; events
wait in memory for the database, so an import by an agent never delays a block (N11). "Has it closed?" is one check after 5 seconds, not a poll. While an
application is closing and has a question open (window disabled or an owned window visible) it is left alone;
after 60 seconds the prompt says it may be waiting for an answer and offers to show it.

Always allowed, by window class and program: desktop, taskbar, Start, search, notification and input
windows, lock and sign-in, permission prompts, Settings, Task Manager, Endroll's programs. File Explorer
is always allowed too: its program is also the desktop and the taskbar. Store applications are
identified by the program inside the frame; the frame host itself can be neither listed nor closed.

Exclusions stay private: an excluded application that is blocked appears in events as "Excluded".

Actions for agents: `block_list_create`, `_update`, `_delete`, `focus_allow {app | site, minutes | session}`.
Read: `block_lists`.

## Trial (A0, 2026-12-27)
`cargo run -p end-recorder --example block_trial`, on windows of its own test program:

| Window | After the close request | Minimize |
|---|---|---|
| closes | gone | not needed |
| refuses | open | works |
| asks about unsaved text | seen as asking; a second request never reaches it | works |
| hides in the notification area | hidden, program goes on | left hidden |
| restores itself | open | works, back within 1.2 s |
| hangs | open | returns at once, no effect; nothing waits for it |

Every close request returned in under 0.1 ms. Not tried: Notepad and a Store application (`-- apps`, needs a
second monitor and Notepad closed), an administrator window, a real chat program, an editor with unsaved
text (AC42). A question drawn inside a program's own window is not recognised and counts as refusing.

## Tasks
- [x] A0 Spike on the machine: close and minimize against an administrator window, a hiding chat program, a
  Store application, editors with unsaved text; write the results here - verify: table in this file
- [x] A1 Shared base: database step, history kinds, `Policy` types, pipe and agent names - needs: A0; owns: all
  shared files
- [x] A2 [P] Lists - needs: A1; owns: `crates/time/src/lists.rs`; verify: `cargo test -p end-time list_`
- [x] A3 [P] `Policy` and `Blocker` - needs: A1; owns: `core/src/block.rs`, `focus/blocker.rs`; verify: AC40
- [x] A4 [P] `windows.rs` with small test programs that close, refuse, ask and hide - needs: A1; owns:
  `recorder/src/windows.rs`, `recorder/examples/`
- [x] A5 [P] Lists in the Focus view, with a picker of running and recently used applications - needs: A1; owns:
  `src/focus/lists/`
- [x] B1 Wiring, prompts, summary counts, agent functions - needs: A2 to A4
- [x] C1 `scripts/block-check.ps1`, walk, release build, documents - verify: AC41, AC42 by hand

## Risks
- Closing by default may annoy more than it helps (no study supports it). The owner kept it after being told
  ([record](../../history/records/2026-12-27-closing-stays-the-default.md)); "minimize" is per application.
- An allow list can lock out something needed: "Allow this session" and pausing are one click, also in the
  tray.
- A program with unsaved text open for the first time after start may restore old work; closing asks as
  usual.
- Tests must use their own test programs and never close the user's: `block-check.ps1` runs with a list that
  names only them.
