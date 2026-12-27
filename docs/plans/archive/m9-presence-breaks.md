---
status: done
milestone: M9
updated: 2026-12-27
---

# M9: presence, breaks and check-ins

Covers S16, R75 to R79 and AC46, AC47 of [../SPEC.md](../../SPEC.md). Needs [M6](m6-focus-sessions.md); rules by
website need [M8](m8-browser.md). Presence (A1) depends on nothing and can be built earlier.
Research: [breaks and presence](../../directions/further-ideas.md), [check-ins](../../directions/focus-sessions.md#check-ins).

## Settled decisions
All are the agent's.
- **Ask Windows two questions when the idle time runs out**: is the display kept on, is the microphone in
  use. Rejected: sound playing (music would count), the media controls (only some programs, paused state
  unclear), full screen (a forgotten window counts).
- **Time without input is its own period, marked**, starting at the last input. So reports can tell it
  apart and a correction hits only it.
- **A break is a pause of the session** with a kind and an end. Rejected: a second state machine.
- **"Break" is a mark on a project.** Rules, assignments, corrections, reports and undo work at once.
  Rejected: separate break rules and marks. The AI's Sort activity never picks such a project (no judging
  of content by a model).
- **Breaks and check-ins off until set.** No interval is supported by research; 50/10 and 60 minutes are only
  what the fields offer first.
- **No text in prompts**: typing would need the keyboard. A note goes into the Focus view.

## Design
Two database steps, so presence can come alone: `spans.passive INTEGER DEFAULT 0`; and `projects.is_break INTEGER
DEFAULT 0` (also in the history's row shape) with a project "Break" (an existing project of that name is
marked instead).

- **Tracker**: at the idle deadline it emits `ReadPresence`; the answer comes back as an event. Yes: the
  period so far ends at the last input and a passive one begins there; next question after one minute. No:
  the passive period ends at the last yes. Input ends it at once. After `presence_limit_ms` (3 hours) without
  input: no. The question about time away (R41) counts from the end of the passive period.
- **Break clock** (`focus/breaks.rs`, pure): work since the last break, from tracker events and the
  `Sorter`; away or break time of at least the break length resets it. Due: prompt through `prompt_offer`.
  "10 more minutes" sets the next due time and is counted. Outside sessions "okay" only starts the break.
- **Check-ins** (`focus/checkins.rs`, pure): interval counted in time without pauses. Within ten minutes of a
  break prompt the check-in is left out. Ticking a goal in the prompt uses `goal_done`.
- Settings: `presence`, `presence_limit_ms`, `breaks {every_ms, length_ms, always}`, `checkin_every_ms`.
- Agents: `focus_control` gets `take_break`, `end_break`, `postpone_break`; `focus_checkin` answers one;
  events of a session show both.

## Trial (A0, 2026-12-27)
`cargo run -p end-recorder --example presence_trial`, with Playwright's Chromium without a window:

| Case | Display kept on | Microphone in use |
|---|---|---|
| Nothing | no | no |
| Video playing, muted or at volume zero | yes | no |
| The same video paused | no | no |
| Sound only | no | no |
| A program recording for six seconds (nothing kept) | no | yes, only while open |

Not tried: calls with and without video, a muted call, full-screen video and games, a music player, a voice
assistant that holds the microphone.

## Tasks
- [x] A0 Spike on the machine: the two questions during a playing and a paused video, music, calls with and
  without video, muted, a full-screen game; results here
- [x] A1 Presence: its database step and the tracker - needs: A0; owns: `tracker.rs`, `tracking.rs`; verify: AC46
- [x] A2 Break projects: database step, sorter, reports, sort - needs: A1; owns: those files
- [x] A3 [P] Break clock and check-ins - needs: A2; owns: `focus/{breaks,checkins}.rs`; verify: AC47
- [x] A4 [P] Settings, Focus view, projects, agent functions - needs: A2
- [x] C1 Wiring, walk, release build, documents

## Risks
- A stuck program can keep the display on for good; the limit and the mark contain it.
- An unmuted voice assistant may hold the microphone all day: A0 looks for it. If so, the microphone
  counts only for a list of programs.
- Prompts may still annoy. Everything is off until set, and the answers per session show whether they are used.
