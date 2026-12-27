# What users like and dislike

Asked for by the owner, 2026-12-27: bring in what users like in comparable applications and fix what
they dislike. Status: research, nothing adopted ([README](README.md)).

The products, sources and numbers are in the workspace's reference folder,
`C:\Dev\Agentic\References\endroll`, not here. Evidence is **strong** (an issue with dozens of
votes, or a repeated theme across products), **some** (several users) or **weak** (one or two
users, or a summary only). All samples are small. "Endroll today" was read in SPEC and code, not tested
again. The proposals are the agent's.

## Keep: what users like and Endroll has
- **Tracking without effort.** The most repeated praise. New features must not ask for upkeep.
- **Data that stays on the computer**, no account. People left cloud trackers over this.
- **Seeing the real day against the imagined one**, on a timeline, and naming it afterwards.
- **A question on return** from time away, instead of guessing.
- **Little load on the computer.**

## Fix: what users dislike

| Complaint | Evidence | Endroll today | Proposal |
|---|---|---|---|
| Watching a video or call counts as away | strong | **Has it.** No input for 3 minutes ends the period; a known limit in ARCHITECTURE | Do not go idle while a program plays video or holds the screen awake; to be researched |
| Browser time is one lump; no rules by website | strong | **Has it.** Titles only | [Websites in the time record](further-ideas.md) |
| Constant sorting and correcting of categories | some | Partly solved: rules, Sort activity, repeated sorting becomes a rule | Measure how much stays unsorted in a real week |
| Forgetting to start or stop the timer | weak | Solved after the fact: suggestions, time away. Not noticed while it happens | Offer to start one after a while of activity that belongs to a project, quietly in the tray |
| Idle prompts too early or never | weak | Asks only on return, one threshold; covered by tests | Keep |
| Wrong totals: double counting, time given to another program | some | One period at a time, computed by one set of functions (R45) | Check with a full-screen game |
| Private things recorded | some | Excluded applications; screenshots off at start | Exclude by title text or website as well |
| Screenshots fill the disk | weak | Size and age limits (R17) | Keep |
| A score, or data that stops being useful once known | weak | No score | Show change over time and goals, no single number |

## Lessons for each direction

### Blocking
- **Liked:** it simply works, it is hard to slip around, and it can be adjusted finely.
- **Disliked:** gaps such as private windows or a second browser (some); having to end the whole
  session to see one thing, then forgetting to restart (weak); confusing setup (weak); a block or
  uninstall that leaves the computer in a bad state (weak, but severe).
- **What works:** in an experiment, an easy way to turn back reduced use most, a short wait also
  helped, and a message asking to reflect did not. It was on phones, and one author made the
  application studied.
- So: put "back to work" first and largest; allow a single exception for some minutes that ends by
  itself; say openly when a browser is not covered; start with one ready list; removing Endroll or a
  crash must always lift every block.

### Focus sessions
- **Disliked:** fixed 25-minute blocks that cut into concentration (some); breaks that start by
  themselves (some).
- **Wanted:** a small display, starting in the tray (strong), and statistics (some). The tray
  indicator covers the first two.
- So: any length, an open-ended session that counts up, and at the end "continue" as easy as
  "break". Such a session would also cover much of what a stopwatch is wanted for.

### Breaks
- **Disliked:** breaks at the wrong moment: just after returning, during a call, in full screen,
  while typing (strong).
- So: count time away, lock and sleep as a break already taken, which the tracker knows; wait for a
  pause in typing; stay silent during calls and full screen; never cover the screen.

### To-dos
- **Liked:** to-dos and time in one place.
- **Disliked:** sync that loses or duplicates (some). Applications with their own list are asked for
  ever more to-do features: due dates, subtasks, boards (strong).
- So: both speak for one list outside Endroll, as
  [To-dos with Franziska](todos-with-franziska.md) proposes.

### Day review
- **Liked:** a short guided start and close of the day (some). The planning half belongs to
  Franziska; the closing half fits Endroll's day review.

## If only three things are taken up
1. Count watching and calls as present: the strongest complaint that Endroll shares, and every
   report and break depends on it.
2. Time per website, which blocking needs as well.
3. Open-ended focus sessions with "back to work" and single exceptions as the first form of blocking.

## Not covered
Endroll's own user has not been asked which of these they feel. One large discussion site was not
read, and some review sites refused automated reading.
