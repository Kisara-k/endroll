# App and website blocking

Proposed by the owner, 2026-12-27. Status: possible direction, not adopted ([README](README.md)).

## The idea
Block lists of applications and websites that apply during a [focus session](focus-sessions.md), on
a schedule, or after a daily allowance is used up.

## Does it help
- A one-week field study with 32 information workers found higher self-rated focus and productivity
  with online distractions blocked, most for people prone to social media. People who already felt in
  control worked longer without breaks, linked to higher stress (verified in the abstract; small and
  exploratory). Blocking should therefore come with [breaks](further-ideas.md).
- A university summary says gradually tapering off worked better than an immediate block, in a test
  with over 200 people (reported from a search result; the page could not be opened). That favors
  allowances over all-or-nothing.
- An option to turn back, and a short wait, reduced use in a phone experiment; a message did not.
  Details and user complaints: [user opinions](user-opinions.md#blocking).

## Applications (proposed approach)
The recorder already gets an event whenever another window comes to the front (verified,
`crates/recorder/src/input.rs`). When that window belongs to a blocked application, Endroll covers or
minimizes it and says why, with "back to work" first, then "allow for 5 minutes" and "end the session".

- Fits the constraints: no administrator rights, service or polling. The hook callback only passes
  the event on (N5); the reaction happens elsewhere.
- Never end the process: unsaved work would be lost.
- To test first: windows of programs running as administrator probably cannot be minimized by
  Endroll (unverified).

## Websites

| Way | Administrator | Covers | Assessment |
|---|---|---|---|
| Browser extension | no (expected) | browsers where it is installed | proposed |
| Hosts file | yes (reported) | whole computer and all users, whole domains only | against the constraints |
| Windows Filtering Platform | yes by default (inferred from the documented access rights) | all programs | against the constraints, most work |
| Window title only | no | sites that name themselves in the title | unreliable; titles are not addresses |

How the extension would work:
- The browser blocks by rules the extension sets. Blocking needs no access to page contents;
  redirecting to a block page of our own needs permission for those sites (verified, Chrome).
- The extension reaches Endroll through a small helper program that the browser starts, registered
  for the current user (verified, Chrome). The helper would talk to the recorder over the existing
  local pipe, so the recorder still gets no network code (R55).
- Rules can be kept across browser restarts (verified), so a session's rules must be removed when it
  ends, also when Endroll crashed.
- Installation: on Windows, Chrome takes extensions from outside only through its Web Store, and
  the user must confirm (verified). Loading it unpacked in developer mode is the likely route for
  personal use (unverified). Firefox needs Mozilla's signature but allows distributing it yourself
  (verified).

The same extension could supply [websites for the time record](further-ideas.md).

## How strict
Existing blockers offer locks by timer, long random text, password or restart, and can close a
browser whose extension is off (reported). Proposed: start soft, where ending a block early is always
possible but takes a short wait and is recorded. A user with full rights on their own computer can
get around any lock, and a strict one risks shutting them out of something they need.

## Points to settle
1. Soft blocking only, or an optional lock?
2. Which browsers?
3. May agents start a block, end one, or change the lists? Proposed: start yes; end or loosen only by
   the user.

## Sources
- [Mark, Czerwinski, Iqbal, CHI 2018](https://www.microsoft.com/en-us/research/publication/effects-individual-differences-blocking-workplace-distractions/)
- [Carlson School on social media blockers](https://carlsonschool.umn.edu/news/do-social-media-blockers-actually-boost-productivity) (not opened, refused)
- Chrome: [declarativeNetRequest](https://developer.chrome.com/docs/extensions/reference/api/declarativeNetRequest),
  [native messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging),
  [installation outside the store](https://developer.chrome.com/docs/extensions/how-to/distribute/install-extensions)
- [Firefox signing and distribution](https://extensionworkshop.com/documentation/publish/signing-and-distribution-overview/)
- [Windows Filtering Platform access control](https://learn.microsoft.com/en-us/windows/win32/fwp/access-control)
- [Hosts file and per-user blocking](https://learn.microsoft.com/answers/questions/460126/how-to-block-a-website-for-a-standard-user-in-wind.html) (search result only)
