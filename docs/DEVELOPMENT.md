# Development

How to work in this repository: commands, verification, conditional rules and optional tooling.

## Commands and verification

Exact commands live in one place, the Commands list in [../AGENTS.md](../AGENTS.md). Convention:

- Run from the repository root, copy-pasteable, with prerequisites and tool versions stated.
- Use the toolchain's native task runner (package scripts, make or just, cargo, dotnet, gradle, and so
  on). Add a repository script only when a check needs several steps, and commit it.
- One **Verify** command runs the project's whole check set (build, tests, lint and format, type
  checks) and exits non-zero on failure. People, agents and CI run the same command. Where checks can
  be scoped (a package, a test path, changed files), document how, so a commit can run the checks that
  apply to its change.
- List a command only after it has run successfully. When tooling changes, update the command (in
  `AGENTS.md`, and in the README quick start for prerequisites, install and run) and note the result
  in [HANDOFF.md](HANDOFF.md). Mark anything not yet run as unverified.
- Each acceptance criterion in [SPEC.md](SPEC.md) names its own check; the Verify command or the
  stated manual steps must cover it.
- Framework-specific commands and specialized scripts are chosen when the project is initialized.
  This template assumes none. Permissions follow the next section.
- **Define the whole command set for the stack**, reproducibly, from the repository root: install or
  setup, run, build, lint and format, type-check (where the language has a checker), test, and the one
  Verify command. A command the stack does not have is written `n/a` with the reason, not omitted;
  a command that has not been run is marked unverified.

### Choosing verification

Pick the cheapest check that would fail if the change were wrong, then widen with the change's scope
and regression risk. Before a commit run the checks that apply to the actual change (the table below;
documentation needs no test suite, a shared interface needs its consumers' tests); the whole Verify
set is for changes whose scope or risk calls for it, for integration points and for CI. Between edits
run only the focused check for what changed. Report which checks ran and which did not.

| Change | Verification, beyond Verify |
|---|---|
| Typo, comment, documentation | The check that covers those files (link check, formatter); no tests |
| Bug fix | A test that fails without the fix and passes with it; the tests of the touched module |
| Behavior or feature | One check per acceptance criterion it serves (each AC in [SPEC.md](SPEC.md) names its own); run the application when the behavior is only visible at runtime or in the UI |
| Refactor | Existing tests unchanged and passing; build and type-check |
| Dependency, build or configuration change | Clean build, full test run, lint |
| Shared code, public interface, data format or migration (high regression risk) | Tests of every caller or consumer, a compatibility or migration check, and the full test run |
| Performance-sensitive change | A benchmark only when SPEC states a performance requirement or the change touches a path that has a recorded baseline; compare against the baseline with a stated tolerance |

Do not invent benchmark or load-test requirements the specification does not have.

### Reading verbose results

- **Use the tool's own concise forms first**: quiet or summary flags, and machine-readable reports
  (JUnit XML, JSON, CSV) that a script can read. Filter only what is still verbose, and never filter
  twice (a command already condensed by a native flag or another filter is read as is).
- **Shortened output may be automatic.** A developer's tooling can shorten the output of a successful
  verbose command before it is read (errors, warnings and summary lines are kept; a header says what
  was cut). Failures arrive in full. When exact output matters, ask for the unfiltered result with the
  tooling's documented bypass instead of inferring what was omitted.
- **Keep the command's exit status.** A shell pipeline reports the last command's status, not the
  producer's: bash needs `set -o pipefail` or `${PIPESTATUS[0]}`; PowerShell needs the native command's
  exit code read immediately after it runs. Prefer a wrapper that runs the command and returns its
  status, and never call a piped command passed without checking its status. Success is the exit
  status plus the expected summary line, not the absence of error text.
- **Keep the evidence reachable.** A summary keeps errors, failures, diagnostic blocks and the
  summary lines; when more is needed, re-run the command unfiltered. Saving the full raw output to
  disk is an explicit choice for one run (for example to search a long log), never a default; read a
  saved log with a targeted search, not in full.
- **Compute locally.** Parse report files and benchmark data with a small script (counts, aggregates,
  comparisons, thresholds) and bring only the result into the conversation. Parsers for this project's
  report formats, its benchmark workloads and its baselines live in this repository beside the Verify
  command, are tested on small inputs, and are documented in [ARCHITECTURE.md](ARCHITECTURE.md) when
  they matter. Store a baseline only for a metric the project actually tracks, with the conditions it
  was taken under.

### Runtime and UI verification

A build, type-check, lint or unit-test pass shows the code is well-formed and meets what the tests
encode. It does not show how the running application looks or behaves. Report the highest level of
evidence actually reached, and never write "works" for a lower one:

| Level | Shows | Typical evidence |
|---|---|---|
| Static | The code compiles, type-checks and lints | build, type-check and lint results |
| Automated | Coded expectations hold | test results, with the report |
| Runtime | The built artifact behaves as required when running | observations from the running application, per criterion |
| Real environment | Behavior that depends on the device, hardware, OS or data | the same observations on the target environment, with the environment recorded |

**When runtime verification is required**: a meaningful UI change (new or changed screen, layout,
rendering, theming, navigation, interaction, accessibility), behavior visible only at runtime, and any
hardware-dependent or performance-sensitive change. A change that cannot be observed running is
reported as verified statically only, with the reason.

**UI acceptance criteria.** State them before the change, as explicit visual and
interaction criteria: the target (viewport or device, theme, locale, accessibility settings), the
starting state, the action, and the observable result. Visual criteria name what is checked (alignment,
clipping, legibility, state styling, empty/loading/error states); interaction criteria name the input
(pointer, keyboard, touch, focus order, gesture) and the response. Each criterion names its check.
Only lasting behavior goes in [SPEC.md](SPEC.md); polish criteria stay in the plan.

**Choose the mechanism from the project's official documentation**, in this order, and record the choice
in [ARCHITECTURE.md](ARCHITECTURE.md): the project's own UI or component tests run by Verify (the
framework's supported test tooling: browser automation or WebDriver for web, the platform's UI automation
for native desktop, instrumentation tests for mobile); the framework's preview or hot-reload for a quick
visual look; interactive browser or desktop control for exploratory checks. Do not add a UI automation
framework only to verify one change; where no mechanism exists, write manual steps with the expected
observation and report the criterion as not machine-verified.

**Procedure.**
1. Build the artifact the criteria apply to (a release-like build when performance matters).
2. Launch it on the target named by the criteria and run each criterion in turn.
3. Record per criterion: pass or fail, what was observed, and the environment and commit it ran on.
4. Fix and re-run only the affected criteria, then stop every process you started.
5. Report criteria that were not run or could not be observed. Do not tick an acceptance criterion
   that was not observed.

**Evidence.** Prefer text evidence (assertions, accessibility or DOM text, logs, measured values) to
images. Capture a screenshot only for a visual criterion that cannot be asserted in text: one per
criterion and state, named by the criterion id, kept out of Git unless it is a committed visual
baseline, and not re-captured to look again. Compare images with the project's own tooling, not by eye
alone, when the project has such a check. Screenshots taken through computer use or a browser tool are
not saved to disk; write evidence with the project's capture command (UI or render tests, a capture
script, browser automation).

**Independent UX review.** Only when the user asks for extensive visual QA, refinement or
compatibility testing, or at a milestone [PLAN.md](PLAN.md) marks for UX review (not after routine UI
changes), put an evidence pack in one directory (out of Git): an image per screen and state at a reviewable size;
numbered PNG frames plus a timing file for motion (not a GIF); an interaction log with measured
input-to-response times; and accessibility or DOM text where available. Compute timing statistics
with a script. Run the `ux-critic` agent (user scope, read-only) with the pack, the UI criteria
and the design intent; fix or explicitly reject its findings, and cap refinement at a few rounds.
Criteria only a person can judge (feel, sound, perceived smoothness, real-DPI sharpness) are marked
`Check: human` in [SPEC.md](SPEC.md), with their measured proxies; report them as not verified until a
person has checked them.

**Hardware-dependent or performance-sensitive changes** (device APIs such as GPU, audio, camera,
sensors, serial/USB or accelerators; rendering and frame pacing; startup; memory, CPU, battery or network
use; concurrency; a stated performance requirement):
- **Baseline first.** Measure before the change and after, on the same environment, workload and
  configuration; discard warm-up runs, take several runs (at least five) and report the median and the
  spread, not one number. Do not compare numbers taken on different environments.
- **Record the environment** with the results: hardware (model, CPU, GPU, memory, driver or firmware),
  operating system and build, tool, runtime and framework versions, application version and commit, build
  type and configuration flags, workload definition (inputs, duration, scenario), power and thermal state,
  the exact measuring command and the date. Keep it beside the results as small structured data.
- **Verify what applies**: which device or backend was really selected; process behavior (single
  instance, child processes, clean exit, no orphans); startup (cold and warm time to first usable state);
  idle and active resource use; latency as percentiles; error handling (device missing, denied,
  disconnected, timeout, invalid input); and the fallback path when the preferred device or feature is
  unavailable, including that the fallback is observable.
- **Simulated environments** (emulators, simulators, CI runners, virtual displays) do not prove hardware
  behavior: say which environment was used and what remains unverified.
- **Bound the output**: take bounded log excerpts (a process-filtered tail, never an unbounded stream),
  write measurements to structured files, and summarize them with a script before reading them.
- **Budgets are gates.** A performance or resource budget in SPEC is checked on the release build and
  its result (values, environment, commit, command) is saved in the place the criterion names; measure
  what the criterion states, or name the proxy used. A budget failure caused by the current change is
  fixed in that change. Freezes, leaks and busy loops found during any work are bugs, fixed at their
  root cause. When a budget fails without an evident cause, or the user asks to investigate or improve
  performance, use the `performance-investigation` skill.

## Permissions and security

Three scopes, never mixed. **Personal protections** (credential stores, destructive and external
actions) live in the developer's user settings and apply to every project; do not repeat them here.
**Shared repository settings** (`.claude/settings.json`, committed) hold `deny` rules only: secret
files, key material, generated artifacts and sensitive directories that this project actually has.
No `allow` rules and no machine paths in the shared file (an allow rule is a grant to every clone).
**Local settings** (`settings.local.json` beside it, ignored by git) hold one person's allowances.

- A `Read` deny rule covers Claude's file tools and the file commands it recognizes in a shell, not
  every shell tool or script that opens a file by itself. Treat it as a guard against accidents; keep
  real secrets out of the working tree (an environment variable or secret manager) and out of Git.
- Do not deny what debugging and tests need: deny secrets and generated output, not source, logs of
  your own app, test fixtures or `.env.example`.
- Edit the deny list when the project gains a secret location, a generated directory or a sensitive
  data store, and check that the pattern matches (`Read(path)` rules use gitignore syntax anchored at
  the project root).
- When the application holds sensitive data, calls external services or requests sensitive
  permissions, keep docs/security.md: what is protected, data flows and external services, permissions
  requested and why, risks (each accepted by the owner, quoting their yes and its date, or open),
  and how to re-check them. Link it from the documentation map.
  Skip the file when none of that applies.

## Changing the code

Scale the process to the change; do not add ceremony to look thorough.

| Size | Examples | Process |
|---|---|---|
| Trivial | Typo, config value, a bug with a known one-place cause | Make the change, run the relevant check. No write-up. |
| Ordinary | A bug to diagnose, a feature or refactor in up to three substantive files with one sensible approach | The steps below, kept in chat or the commit message. |
| Substantial | More than three substantive files, or: new capability across components, data or interface change, new dependency, real design choices, multi-session work | Plan first, following the structure of [PLAN.md](PLAN.md) (a planning skill or Plan mode can help; see Optional tooling). |

Defaults (a project may adjust them under Project adjustments below):

- **Planning threshold:** a change affecting more than three substantive files needs structured
  planning before implementation.
- **Exploration threshold:** a detailed investigation involving more than three relevant files, or a
  genuinely broad repository investigation, is delegated to read-only exploration (see Exploring and
  delegating).
- **Substantive files** are source, test, configuration, schema and interface files that need
  judgment to change. Do not count generated files (lockfiles, build output, snapshots, generated
  clients), incidental references (an import, a call site or a name updated to follow a change),
  mechanical changes (formatting, bulk renames, version bumps, headers) or documents that only
  record the change.
- The thresholds are about planning and investigation; they do not by themselves call for parallel
  implementation. Planning separately considers splitting a substantial task into independent
  features or components (disjoint files, frozen interfaces, a join point) that can be built
  concurrently, each in its own worktree, followed by integration and verification. Small or tightly
  coupled work stays sequential.
- **Design for modularity where it pays**: cohesion, maintainability, testability, or isolating a
  third-party, platform or I/O dependency behind one boundary. One real consumer is enough to
  justify a boundary; do not add seams for variations nobody needs.

Steps for an ordinary change (a substantial one adds the planning above):

1. **Objective and acceptance.** State what must change and the observable result that shows it
   did (a behavior or command output, not "works"). If [SPEC.md](SPEC.md) covers it, cite the ids
   (R1, AC1); if the change alters required behavior, update SPEC.md with the user's agreement.
2. **Inspect.** Read the code the change touches, its callers, its dependencies and versions, the
   existing tests, and prior decisions (search [history/](history/README.md) before changing
   anything that looks deliberate). Check `git status` first and leave unrelated modifications
   alone. Reuse existing code or a framework feature before writing new.
3. **Baseline and cause.** For a bug, reproduce it and confirm the actual root cause by tracing
   it; do not patch a symptom or a guess. For a change in behavior, run the relevant check first
   so the starting state is known.
4. **Consult authoritative sources** for anything uncertain or version-sensitive (official
   documentation, release notes, source of the installed version), not memory or a README. Note
   the version.
5. **Choose.** Weigh alternatives only when there is a real choice (including "do less");
   pick one and say why. A lasting choice becomes a history record.
6. **Implement incrementally.** One logical step at a time, each left in a working state. Keep the
   diff to the task.
7. **Verify.** Run the focused check for the change, then the checks that apply to it before committing.
   Report each check by its actual command and result as passed, failed or not run (with the
   reason), and what was not checked. A failed or unrun check is never summarized as passing.
8. **Record.** Update ARCHITECTURE.md if the design changed and SPEC.md if requirements did, add a
   history record for a significant decision, failed approach, finding or incident, and update
   [HANDOFF.md](HANDOFF.md) at the points below. Routine edits need none: git has them.

### Exploring and delegating

Prefer targeted lookups to broad context loading: list files (glob), search for a symbol or call
site, trace imports and callers, then read only the relevant function or line range. Do not open
whole files or directories to "get a feel". Check known targets directly; do not delegate what two
searches answer.

Delegate to a read-only explorer when the exploration threshold above is met. Use a dedicated
read-only explorer agent if one is configured (see Optional tooling), otherwise the platform's
built-in exploration agent. Delegation moves search output out of the main conversation; it does
not make the answer better, and each agent costs tokens, so do not delegate for its own sake.

A delegated agent starts without this conversation and may not load this repository's instruction
files, so the brief must stand alone:

- **Question**: one focused question, and why it matters to the change.
- **Constraints**: the rules and decisions that bear on it (copy the few relevant lines; do not
  attach whole documents), plus: read-only, no builds or edits.
- **Candidates**: paths, symbols, modules and areas to start from, and what to skip.
- **Report**: concise findings with `path:line` and symbol references, dependencies, risks,
  unresolved questions and what was not checked. No source dumps.

Treat the report as a claim: open the files the design will rest on before relying on it. Do not
preload unrelated skills or reference documents into an agent. Run independent investigations in
parallel only when they do not depend on each other.

Exceptions, recorded in one line when used: delegation is unavailable or denied (permissions,
platform), or its cost is clearly disproportionate (a few small files; briefing costs more than
reading). Then investigate directly with the targeted techniques above, in narrow steps.

Project adjustments: none. (Record a changed threshold or exception here, with the reason.)

### Checkpoints, history and handoffs

There is no separate changelog: `git log` holds changes, [history/](history/README.md) holds the
reasoning, and [HANDOFF.md](HANDOFF.md) holds the current state.

- **Commit checkpoint** (one logical change, Verify passing; procedure under Committing below). If
  the change involved a real decision, a fix attempt that failed, a rejected approach or a
  finding, write the history record in the same commit, citing the relevant commits (`commits`
  field) and the verification run. Tick finished tasks in [PLAN.md](PLAN.md).
- **Stopping, switching agents, or before clearing or compacting context**: overwrite HANDOFF.md first
  (goal, constraints, state with verified or unverified labels, working tree, next steps, relevant
  files and records, last verification run). Context cannot be recovered after it is cleared.
- **Resuming**: read HANDOFF.md, confirm real state with `git status` and `git log` since the
  commit that last changed it (`git log -1 -- docs/HANDOFF.md`), open only the plan and history records it lists, then run Verify before building
  on it. Treat the handoff as a claim, not as proof.
- **Milestone done**: also snapshot the handoff to `handoffs/archive/YYYY-MM-DD-<slug>.md` (create
  the folder if absent; snapshots are not edited), and replace PLAN.md with the next plan.
- Keep each document to its job: the handoff does not copy history, and history does not track
  progress.

### Committing

Plain Git is sufficient. Commit at meaningful checkpoints (a working, verified, logical unit) as
part of any authorized development task; no separate request is needed. Skip commits only when the
user said not to commit.

1. **Review the tree.** `git status --short`, then `git diff` (unstaged) and `git diff --cached`
   (staged). Sort the changes into this task and unrelated work. Unrelated modifications, yours
   or anyone else's, stay uncommitted and untouched; never reset, stash or discard them to get a
   clean tree.
2. **Verify in proportion.** The applicable checks for code or behavior changes (scoped Verify
   where the project documents it, the whole Verify set when scope or risk calls for it); the check
   that covers the files for documentation or configuration changes (for always-loaded instruction files,
   the budget check under Instruction budget). Do not commit a failing build as a
   checkpoint unless the message says it is work in progress and why.
3. **Stage only what belongs.** Name paths: `git add <path>...`; split mixed changes with
   `git add -p`. Do not use `git add -A` or `git add .` unless the status shows nothing else. Then
   inspect what will be committed: `git diff --cached --stat` and the diff itself. Do not
   commit credentials or `.env` files, tokens, keys, logs, caches, temporary or editor files, build
   output or other generated artifacts, or large binaries (use Git LFS or leave them out). Fix a
   missing `.gitignore` rule instead of committing around it. A secret that was staged is removed
   with `git restore --staged <path>`; one that was ever committed needs the user's decision.
4. **Write the message.** Follow the repository's existing style (`git log --oneline -10`). Without
   one: a subject of about 50 characters in the imperative, a blank line, then a body saying why the
   change was made, what was verified (command and result) and what was left out. One logical
   change per commit. Add any attribution trailers the user's instructions require.
5. **Commit.** `git commit` (repeat `-m` for paragraphs). Let hooks run: do not use `--no-verify`
   unless the user says to; fix the cause of a hook failure instead.
6. **Reference, don't copy.** Take the hash from `git log -1 --format=%h`. Cite it where it helps a
   reader: the `commits` field of a history record about the work, and the handoff's Done list.
   Never paste a diff into either; git has it. A file cannot name the commit it is saved in, so a
   record or handoff committed together with the work cites only earlier commits; its own commit
   is found with `git log -1 -- <path>`. Commit the handoff with the work it describes.
7. **Push ordinarily.** When the repository has a remote, push the branch after committing a
   finished, verified change: an ordinary push that only adds commits (set upstream on first push);
   skip it mid-task or while checks fail. Force-push, remote branch deletion, mirror or prune pushes,
   opening a pull request, publishing and anything else that changes external state need the user's
   explicit authorization each time. Rewriting local history (`--amend`, `rebase`, `reset --hard`,
   `branch -D`, `clean`, `stash`) is ordinary local work and needs no approval; as a habit, avoid
   rewriting commits that were already pushed or shared, and say what was discarded when it was not
   obviously disposable. Do not create commits just to test the procedure.

Optional helper: `git diff --cached` review can be automated with a helper that flags staged
secrets, credential files, transient or generated files, large files and unrelated leftovers (see
Optional tooling). It supplements the manual review and does not replace it.

### Isolated worktrees

Default: one checkout, one writer, sequential. Add a separate Git worktree for a writer only when
the plan calls for parallel work (independent tasks, disjoint owned paths, frozen shared
interfaces, a join point) or when an experiment must not disturb the main checkout. Plain Git is
sufficient (`git worktree`); tools that create worktrees differ in base commit, location, branch
naming and cleanup, so verify the result instead of assuming it.

**Roles.** One coordinator decides whether to parallelize, implements the prerequisites (shared
interfaces, foundations) itself, briefs each worker, reviews, integrates and updates the shared
documents. Workers only implement their task. The width of a wave is the number of independent
ready tasks that are worth a cold start, reduced for shared runtime resources (ports, databases,
heavy test suites), install cost, review capacity and usage limits; there is no fixed number.
Read-only exploration is separate from this and never a reason to parallelize. A worker brief
holds only: task and plan reference, base commit, branch, owned and off-limits paths, frozen
interfaces, the constraints that apply, acceptance criteria, Install and Verify commands, and the
report expected. Authorized parallel work includes, without separate approval: creating worker
branches and worktrees, worker commits, merging, resolving conflicts that keep both intents, and
removing worktrees and branches that are merged and clean.

**Start from a committed base.**
1. Commit the foundation (shared interfaces, the plan) on the integration branch. A worktree is
   cut from a commit: uncommitted and unmerged work is invisible to it. Unrelated uncommitted work
   in the main checkout stays where it is.
2. Record in the plan, for each dispatch (a wave of workers started together): the base commit
   (full hash of the integration branch tip, read just before the workers start, with no commit
   on that branch in between) and the integration branch; and for each worker: task ids, owned
   paths, off-limits paths and its branch. The base belongs to the dispatch: a later wave is based
   on the then-current integration tip, and the integration branch moving on while workers run is
   normal (merging handles it). A running or resumed worker keeps its dispatch base.
3. One worker, one branch, one worktree (Git refuses the same branch in two worktrees). A worktree
   a tool creates already has its own branch: use it and record the name the worker reports; do
   not add a second one. When you create the worktree yourself, name the branch for the task, for
   example `<type>/<plan-slug>-<task-id>`, with `git worktree add -b <branch> <path> <base-commit>`
   where `<path>` is inside the project's own worktrees folder (never a sibling directory). Only a
   worktree with no branch (detached HEAD) gets one, while it is clean and the name is unused:
   `git switch -c <branch> <base-commit>` (`-c` refuses an existing name). Never reset, stash,
   clean or force anything to get aligned.
4. **Verify the start** before any work: `git rev-parse HEAD` equals the full base hash
   (`git rev-parse <base-commit>^{commit}`), the branch is not the integration branch and
   `git status --short` is clean. A resumed worker already on its branch keeps its commits and
   changes instead, and `git merge-base --is-ancestor <base-commit> HEAD` must succeed. A start
   that is not the recorded base is drift: stop and find the cause. If the integration branch was
   advanced deliberately, give the worker a new brief with the new base; otherwise treat it as a
   tool fault. Set up a new worktree only when the old one holds no work.

**Where commands run.** A worker runs every command from its own worktree, the coordinator from the
main checkout. Do not chain a directory change with Git (`cd x; git ...`): Claude Code treats that as
a repository-trust risk and asks. When one command must reach another worktree, use `git -C <path>`
with a path inside the project's worktrees folder; that is a convenience for the coordinator, not a
way around a refusal (a worker never needs it).

**Keep commands plain.** Run each Verify command exactly as written, one per call, with its exit
status visible: no `| tail`, `2>&1 | ...` or `;` chains around a test run (a pipe reports the last
command's status, not the test's, and every part of a chain needs its own approval). If the output
is too long, use the project's quiet or report option, not a pipe. For cleanup write every worktree
path and branch name out literally, one command each; never loop over them or use shell variables,
command substitution or globs (Claude Code cannot check a value it has not seen and asks). Copy the
names from `git worktree list --porcelain` and `git branch --list` first, so each one is validated.

**Prepare the worktree.** It is a fresh checkout of tracked files only. Ignored files (installed
dependencies, build output, local configuration, `.env`) are absent: run the Install command from
[../AGENTS.md](../AGENTS.md) there. Copy a local configuration file only when it is needed and
holds no secret. Never copy credentials automatically: if a worker needs one, the user decides per
file, and an environment variable or secret manager is preferred. Do not symlink dependency or
build directories between worktrees unless the project says it is safe.

**Share nothing by accident.** Branches, tags, the stash, hooks, remotes and repository config live
in the shared `.git`: a commit on a worker branch is visible to every worktree at once, and a stash
made in one is visible in all. Use only the owned paths. Shared files (this handoff, the plan,
lockfiles, indexes, instruction files) are edited by the integrator only; a worker reports needed
changes instead. A worker never pushes, rebases or merges, never rewrites history it did not make
(other branches, commits that existed when it started, shared or pushed commits), and commits
locally under Committing above, staging only owned paths.

**Worker report** (final message): branch, base commit, commits (hashes), verification command and
result, paths changed (all inside the owned set, or which were not), needed interface or shared-file
changes, unresolved questions.

**Integrate** (the integrator, locally; afterwards push the integrated branch ordinarily, as in step 7):
1. For each worker branch check the boundary and the content before merging:
   `git log --oneline <base>..<branch>`, `git diff --name-only <base>...<branch>` against the owned
   paths, and run Verify on the branch.
2. Integrate in dependency order (shared interfaces, providers, consumers, wiring), one branch at a
   time. Fast-forward (`git merge --ff-only`) when the integration tip is an ancestor of the
   branch (one worker, or the first of several). Use a merge commit that names the branch, task
   ids and verification (`git merge --no-ff`) when histories have diverged, when the worker's
   commit lineage is worth keeping, or when the project's convention says so; a convention the
   project sets (always merge commits, linear history) is followed. Rebase or squash only unpushed
   local branches and only when that convention calls for it, never commits that were pushed or
   shared.
3. If the main checkout holds unrelated uncommitted work, integrate in a clean temporary worktree
   on a new branch (`integrate/<plan-slug>`) and fast-forward the real branch with
   `git merge --ff-only` once it is clean.
4. Run Verify after every merge. That merge is the checkpoint.
5. **Conflicts.** Stop and read both sides (`git status`, `git diff`, `git log --merge -p <path>`).
   A conflict inside owned paths means the boundary was wrong: that is a replanning trigger. Keep
   both intents; do not use blanket `-X ours` or `-X theirs`; regenerate lockfiles and generated
   files instead of hand-merging them; ask the user when the two behaviors cannot both hold. Then
   re-run Verify. `git merge --abort` returns to the pre-merge state; use it if the resolution is
   unclear, and tell the user.
6. Update the plan, the handoff (it lists every worktree: `git worktree list`) and, for a decision
   or failed approach, the history, in the integration checkout only.

**Clean up** only what is finished, and never silently:
1. `git worktree list --porcelain`. For each linked worktree: `git -C <path> status --short`
   (modified or untracked files), `git log --oneline <integration-branch>..<branch>` (commits not
   merged), and whether it is locked.
2. Clean and merged: `git worktree remove <path>`, then `git branch -d <branch>` (lowercase: it
   refuses an unmerged branch). `git worktree prune --dry-run` lists stale entries whose folders
   are gone.
3. Dirty, unmerged or locked: by default keep it and tell the user what is in it and where. Forced
   removal (`--force`, `git branch -D`) of this repository's own worktrees and branches is permitted
   without approval when the work is known to be disposable or already integrated; it is a judgment
   call, not a gate, so look at what would be lost first. Untracked files worth keeping are
   committed or moved first.
4. Do not move a worktree folder by hand; `git worktree move` it, or `git worktree repair` after a
   move.

Limits: Git documents multiple checkouts as experimental, and submodules are poorly supported
(removal needs `--force`, moving is refused), so avoid worktrees in repositories with submodules.
Tools that start sessions or subagents in worktrees have their own defaults and cleanup rules; read
and follow them, but the verification of the base and the checks before cleanup above still apply.

### Evidence

Label what you report, in chat, plans, handoffs and records:

- **Verified**: observed or reproduced by running it, or read in the code or official source at a
  stated revision.
- **Reported**: asserted by a README, comment, issue, person or earlier session; not confirmed.
- **Proposed**: intended or designed behavior, not implemented.
- **Unknown**: not yet established. Name it; do not fill the gap with a guess.

A README claim, a design document or a TODO is never evidence that something works. Where
implementation details matter (a dependency's behavior, an upstream project studied, a bug in a
specific build), record the revision: commit hash, release version or file hash, and the date.

## Conditional rules

Constraints that apply to only some paths go in `.claude/rules/<topic>.md`, one topic per file, with
`paths:` frontmatter (glob patterns relative to the repository root). The directory starts empty.
Create a rule only for paths that exist and for a concrete, non-obvious constraint; never a
placeholder. When the first rule exists, add the pointer bullet given in the maintainer note of
`AGENTS.md`. Claude Code loads a rule when it touches a matching file. Other agents: before editing a
file, read the rule whose `paths:` match it. Rules are plain Markdown and are not repeated elsewhere.

## Instruction budget

`AGENTS.md` and everything always loaded with it (imports, rules without `paths`) should stay within
about 500 tokens. This is a local convention, not a platform limit. No exact local tokenizer for
Claude exists; a rough manual check is about 1,400 characters of English Markdown. A checker script,
where available, gives a conservative estimate.

Whenever always-loaded instructions change (`AGENTS.md`, `CLAUDE.md`, their imports, rules without
`paths`), not only at setup:

1. Merge the new guidance into the line it extends or replaces; do not append a near-duplicate.
   Constraints for specific paths go in a rule with `paths:`, procedures and background in this
   directory, not in the always-loaded files.
2. Check the budget before committing: run the instruction budget checker where available and fix
   its errors; otherwise count the characters of those files together (excluding block comments) and
   keep them under the roughly 1,400 above. Parent-directory, personal and path-scoped rule files are
   not part of this count.

## Optional tooling

Nothing here requires personal skills or scripts. The documents are self-describing and the manual
procedures are always sufficient; tools only automate them and are not stored in this repository.

| Task | Manual fallback | Optional automation |
|---|---|---|
| Check the history index, find records | Follow [history/README.md](history/README.md); search `INDEX.md` | a history helper script or skill (index, duplicate and reference checks, search) |
| Write or resume a handoff | Follow the headings in [HANDOFF.md](HANDOFF.md) and plain `git status` / `git log` | a handoff skill (git facts, staleness and portability check, milestone snapshot) |
| Review staged changes before a commit | Steps 1 and 3 under Committing | a handoff-skill helper (`staged`) |
| Delegated exploration | Targeted search and reads, as above | a read-only explorer agent; the platform's built-in exploration agent |
| Plan a feature | Follow the structure of [PLAN.md](PLAN.md) | a planning skill, Claude Code's Plan mode |
| Budget check | Character count above | an instruction budget checker |
| Condense verbose command output | The tool's quiet flag, or redirect the output to a file and search it | an output-trimming wrapper that keeps the command's exit status, errors and summary lines (raw output saved only on request) |
| Record the measuring environment | Write hardware, OS, versions, build type and workload by hand beside the results | a script that captures the environment as structured data |
| Summarize test or benchmark reports | The framework's summary; read the exit status | a local script or helper that parses JUnit, JSON or CSV and computes aggregates and regressions |
