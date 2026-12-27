---
status: done
milestone: M8
updated: 2026-12-27
---

# M8: websites, recorded and blocked

Covers R70 to R74 for websites, N12 and AC43 to AC45 of [../SPEC.md](../../SPEC.md). Needs [M6](m6-focus-sessions.md)
and `Policy` from [M7](m7-app-blocking.md). Research: [../directions/app-and-website-blocking.md](../../directions/app-and-website-blocking.md#websites).

## Settled decisions
All are the agent's.
- **One extension for Chrome, Edge and Brave** (from version 120), loaded from a folder. Rejected: the
  web store (review, account) for one user; Firefox now (signing, second manifest).
- **No access to page contents.** Permissions: blocking rules, tabs, native messaging, alarms, storage.
  Chrome words the tabs permission as "Read your browsing history"; the guide says why.
- **Rules that end with the browser session**, never lasting ones: a fault cannot leave a site blocked.
- **Two layers**: rules before loading, and a look at each tab's address for pages already open, moves
  inside a page and pages from a site's offline worker.
- **A small helper program between browser and recorder**, over its own pipe. Rejected: a local web
  server in the recorder (R55).
- **A website is attached only when the extension reports that window as focused and its title is not empty
  and begins the Windows title.** The report is dropped when the browser loses the front. So a private
  window, another profile or a late message gives no website instead of a wrong one.
- **A browser period is written once its website is known, or after two seconds without one**; then, if the
  extension is connected in that browser, without its title. An excluded website's title is so never
  stored.

## Design
| Component | Responsibility | Location |
|---|---|---|
| Extension | Rules from policy, tab check, block page, reports the active tab | `extension/` (TypeScript, own build step) |
| `end-browser` | Helper: native messages to pipe lines and back; tells the extension when the recorder is gone; names the browser that started it | `crates/browser/` -> `endroll-browser.exe` |
| `browser` threads | Pipe `Endroll.<instance>.browser`, connections by browser, policy out, tabs in | `crates/recorder/src/browser.rs` |
| Setup | Writes and removes the registration for the current user, guide, state per browser | `engine/browser.rs`, Settings |

The helper opens the pipe twice, once per direction, so each side can block on plain reads: no async
runtime, no polling. The first line on both is the same random connection id; state is kept per id (two
profiles are two connections), and when one of the two closes, both are dropped. Messages (JSON lines): in `hello{browser, profile, version}`, `tab{title, host, path_hit,
focused}`, `choice{back|allow|session, site}`; out `policy{session, mode, sites, exceptions, ends_ts,
intention, left}`, `clear`. The recorder pushes `policy` on every change. The whole address stays in the
extension: it checks path entries itself and sends the host name.

Lifting (R70): `clear` or the end time lifts at once. Pipe gone: the helper says so, the extension waits one
minute for a restart of the recorder and lifts. Helper gone: the extension reconnects, and lifts after a minute without
success. Browser closed: the rules are gone.

Record (database step): `spans.site TEXT DEFAULT ''`; `rules` rebuilt with the field `site`, keeping its index
and its id counter, so a deleted rule's id is never given again; `assignments.site`, also in the
history's row shapes. An unknown rule field is refused instead of read as application.
A change of website ends a period like a change of title. `Sorter`, reports (`by: site`), `redact` and
`SpanView` learn it. Settings: `record_sites` (on), `excluded_sites`, `excluded_titles` (owner only, one shared
list of such settings instead of today's two).

Not covered (R73): a known browser comes to the front, websites are listed, and no connection of that
browser matches the title within two seconds: say so once.

## Trial (A0, 2026-12-27)
Playwright's Chromium 156 with a temporary profile and local pages; repeated by `pnpm extension:check`.

| Question | Result |
|---|---|
| Block or allow pages by host, beginning of a path | works, subdomains included |
| Redirect to the block page by rule | does nothing without access to pages, so the extension covers the tab |
| Page from a site's offline worker | passes the rules; the look at the address catches it |
| Move inside a page | reported with the new address |
| Restore a covered tab | the page loads again; what was typed on it is lost |
| Registration | `HKCU\Software\Chromium` and `...\Google\Chrome` are read, the profile folder is not |
| Recorder or helper killed | lifted after the set delay |

Not tried: Chrome, Edge and Brave themselves (AC45). Which place Brave reads is not documented, so each
browser gets its own entry.

## Tasks
- [x] A0 Spike in a test browser: rule kinds, a site with an offline worker, moves inside a page, restoring
  a covered tab, killing helper and recorder; results here
- [x] A1 Shared base: database step, message types, settings, the tracker's website event - needs: A0; owns: all
  shared files and `tracker.rs`
- [x] A2 [P] Extension with unit tests for rules, matching and lifting - owns: `extension/`
- [x] A3 [P] Helper and recorder side - owns: `crates/browser/`, `recorder/src/browser.rs`
- [x] A4 [P] Record: sorter, rules, reports, redaction - owns: those files in `crates/time`; verify: AC43
- [x] A5 [P] Setup page, websites in lists, reports and rules - owns: their views
- [x] C1 `pnpm extension:check` (Playwright's Chromium with a temporary profile), release build,
  documents - verify: AC44; AC45 by hand

## Risks
- Developer mode must stay on for a folder extension (Chrome 134 and later). If a browser ends that, the
  unlisted store is the way out.
- **Registration is per user in the Windows registry.** A program started from the Claude desktop app may see a
  private copy of it, so AC45 must be run from the user's own terminal or shortcut.
- Installing the extension in the real browsers is the user's step.
- Test browsers may read another registry place than Chrome: settled in A0.
- A new development dependency (Playwright) and a browser download for it: the download needs the owner's yes.
- `T14` (filtering what the connection gets) is still open; host names pass wherever titles do until then.
