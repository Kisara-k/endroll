# Breaks, presence, websites, goals and day review

Adopted 2026-12-27: websites R71 and R74 (M8), presence, breaks and videos R75 to R77 (M9), goals,
figures and day review R82 to R84 (M10).

## Breaks
- Short breaks help with energy and fatigue (d about .35, 2,335 people, verified) but not measurably
  with performance. **No interval is established**: studies of fixed and self-chosen breaks disagree.
  Nothing was found on postponing or on showing the work left.
- Users dislike prompts while deep in work, typing, in a call or in full screen, and time away that
  does not count as a break.
- So: off until the user sets "after this much work"; 50 minutes with a 10-minute break is offered
  first. The prompt says what is left to do and offers "okay" or "10 more minutes". It waits for a
  pause, for five minutes at most, and stays silent in calls and full screen. Time away counts.

## Videos as a break
A chosen, limited video is a real but probably weaker break than others; feeds and phone checking have
the poorest support (reported). Whether a video is a break depends on what it is, so the user's rules
decide, by application, website or title. Counting it uses what exists: a project can be marked as
"break", so rules, assignments and corrections work as for any project.

## Presence without input
Watching or listening counts as away today, the strongest complaint that Endroll shares.
- Windows can be asked, without administrator rights, whether something keeps the display on, which
  video players and calls must request (verified). A microphone in use catches calls without video.
- Both are single questions asked when the idle time runs out, so nothing polls while the user is idle.
- Limits: it does not say which program asks, and a forgotten video would count for hours, so there is
  an upper limit. Paused videos, music and muted calls are **to test**.

Present and on a break are two facts: a film is both.

## Websites in the time record
The [extension](app-and-website-blocking.md#websites) names the website in front. Only the host name is
kept, never the full address. Websites reveal more than titles, so they follow the same switches,
can be excluded one by one, and private windows are never recorded.

## Goals and limits
"At least 3 hours on Hearthvale", "at most 30 minutes of videos", per day or week. Users like
do-more and do-less goals, planned against actual, and trends. They dislike scores they cannot
explain and streaks that break. A limit can block for the rest of its day or week.

## Day review and figures
One page of facts for a day: time per project, sessions with their goals, breaks, the longest stretch,
switches per hour, what is still unsorted. No user opinion was found on stretch or switch counts, so
they are shown plainly and can be dropped. Interpreting the day belongs to the agent.

## Sources
- Breaks: [meta-analysis 2022](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0272460), [fixed and self-chosen breaks 2025](https://www.mdpi.com/2076-328X/15/7/861), [2023](https://pubmed.ncbi.nlm.nih.gov/36859717/), [video breaks 2024](https://doi.org/10.1038/s41598-024-72825-x)
- Presence: [CallNtPowerInformation](https://learn.microsoft.com/en-us/windows/win32/api/powerbase/nf-powerbase-callntpowerinformation), [what keeps the display on](https://learn.microsoft.com/en-us/windows/win32/power/system-sleep-criteria), [audio session state](https://learn.microsoft.com/en-us/windows/win32/api/audiosessiontypes/ne-audiosessiontypes-audiosessionstate)
