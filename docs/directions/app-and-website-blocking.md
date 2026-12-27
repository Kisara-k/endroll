# App and website blocking

Adopted 2026-12-27 as R66 to R74 (applications M7, websites M8).

## Does it help
- Blocking online distractions for a week raised self-rated focus and productivity (32 workers,
  verified in the abstract). People who already felt in control worked longer without breaks and with
  more stress, so blocking comes with [breaks](further-ideas.md#breaks).
- Blocking that starts by itself for a short time cut distracting visits from 14.8% to 5.5% without a
  loss of felt control (15 workers, verified). Strong lockouts are liked least, weak ones most
  (reported). A meta-analysis found a short-term reduction and no long-term effect (reported by its
  authors).
- An easy way to turn back reduced use most, a short wait helped, a message did not (reported in
  detail in [user opinions](user-opinions.md#blocking)).

## Applications
The owner decided: a blocked application is **closed right after it starts**, by default; if it does
not close, a prompt asks the user to close it. When a session starts and applications that are not
allowed are already open, a centered prompt asks whether they are okay to close.

**What the research says about that:** no study of closing applications was found. Findings on strong
lockouts and user reviews point towards frustration, and one comparable Windows product minimizes by
default while others quit. No report of lost work was found. The default stays as decided; each
application can be set to "minimize" instead, and one click allows it for five minutes.

How (Windows, verified in Microsoft's documentation unless marked):
- Closing is the same request as clicking the close button, so a question about unsaved work still
  appears. The process is never ended: Windows' other route tells programs to save and exit as at
  shutdown.
- The event for "another window came to the front" needs no polling and no administrator rights, and
  the recorder has it already.
- A window of a program running as administrator refuses the close request. Whether it can be
  minimized is contradictory in the sources: **to test**. It takes the "please close it" path.
- An application may only hide in the notification area when closed. That counts as closed.
- Store applications share one host process; the real program must be looked up, and that host must
  never be on a list.
- Some programs restore themselves. Endroll tries a few times and then asks, instead of fighting.

## Block list or allow list
No comparison of the two was found. Users of allow lists report being locked out of essentials and
not knowing which mode is on. So Windows' own windows, Endroll and sign-in prompts are always allowed,
and the mode is shown wherever a session is.

## Websites
| Way | Administrator | Covers | Assessment |
|---|---|---|---|
| Browser extension | no | the browser profiles where it is installed | **chosen** |
| Reading the address bar | no | common browsers | the page loads first, the whole window is hit, breaks with browser updates |
| Hosts file, Windows Filtering Platform | yes | whole computer | against the constraints |

How (verified in the browsers' documentation unless marked):
- Rules that end with the browser block addresses before they load, without access to page contents.
  Pages already open, pages served by a site's own offline worker and moves inside one page are not
  caught, so the extension also looks at the address of each tab.
- The browser starts a small helper that passes messages to the recorder over a local pipe. The
  recorder gets no network code.
- If the recorder ends, the helper notices at once and the extension lifts every block after a minute.
- Chrome, Edge and Brave can share one extension, loaded from a folder in developer mode. Firefox
  needs Mozilla's signature and a second manifest: later.
- Private windows are not covered and not recorded. Endroll says so when one is in front.

## How strict
Soft: ending a session is always possible at once and recorded. "Allow for 5 minutes" becomes
clickable after a short wait. A user with full rights can get around any lock, and a strict one risks
shutting them out of something they need.

## Sources
- [Mark 2018](https://www.microsoft.com/en-us/research/publication/effects-individual-differences-blocking-workplace-distractions/), [automatic short blocking](https://vtseng.github.io/pub/UpTime.pdf), [lockout strength](https://ic.kaist.ac.kr/files/papers/kim2019goalkeeper.pdf), [334 tools reviewed](https://ora.ox.ac.uk/objects/uuid%3A1b26d9f8-8a14-467a-97db-634e583036b5), [meta-analysis](https://elite.polito.it/news/2023/05/31/tochi-dscts)
- Windows: [WM_SYSCOMMAND](https://learn.microsoft.com/en-us/windows/win32/menurc/wm-syscommand), [PostMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-postmessagew), [Restart Manager guidelines](https://learn.microsoft.com/en-us/windows/win32/rstmgr/guidelines-for-applications), [SetWinEventHook](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook)
- Chrome: [declarativeNetRequest](https://developer.chrome.com/docs/extensions/reference/api/declarativeNetRequest), [native messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging), [tabs](https://developer.chrome.com/docs/extensions/reference/api/tabs), [incognito](https://developer.chrome.com/docs/extensions/reference/manifest/incognito), [unpacked extensions need developer mode](https://groups.google.com/a/chromium.org/g/chromium-extensions/c/cTdMVtxxooY)
- Edge: [native messaging](https://learn.microsoft.com/en-us/microsoft-edge/extensions/developer-guide/native-messaging). Firefox: [signing](https://extensionworkshop.com/documentation/publish/signing-and-distribution-overview/)
