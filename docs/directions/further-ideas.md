# Further ideas

Proposed by the agent, 2026-12-27, from comparing focus and time tracking applications with what
Endroll has. Status: possible directions, not adopted ([README](README.md)).

## Worth considering

| Idea | What it does | Builds on | Size |
|---|---|---|---|
| **Breaks** | Suggests a break after a set time of continuous activity, and between focus sessions. Time away already counts as one. | Idle detection (R20), notifications (R36) | small |
| **Goals and limits** | "At least 3 hours on Hearthvale", "at most 30 minutes of videos", per day or week, with progress shown. A limit can trigger [blocking](app-and-website-blocking.md). | Reports (R27) | small to medium |
| **Day review** | One page for the day: time per project, longest stretch without switching, distractions, open suggestions to accept. | Reports, suggestions (R28) | medium |
| **Focus figures** | Longest uninterrupted stretch, switches per hour, best hours of the day. | Activity periods (R20) | small |
| **Presence without input** | Counts watching a video or a call as present instead of away. The strongest complaint about such applications that Endroll shares. | Idle detection (R20) | to be researched |
| **Websites in the time record** | Time per website, not only per browser window, and rules by website. | The extension from [blocking](app-and-website-blocking.md) | medium |

- Breaks matter most beside blocking: the study cited there links blocking to longer work without
  breaks and higher stress for some people.
- Figures come from the application's counting functions, as R45 requires, and describe rather than
  judge: a single productivity score would hide arbitrary weights.
- Websites are more revealing than window titles. They need an exclusion list and the same switches
  before any agent or model sees them, and private windows should never be recorded.

## Left to Franziska
Planning the day, calendar, reminders, habits and goals in life: she has or specifies these
already. Endroll supplies the measured time.

## Not proposed
- Focus music: any player does it, and it needs nothing Endroll knows.
- Streaks, points and rewards: nothing found here shows that they help.
- Phone blocking and focusing with others: outside a local application for one person on Windows.

## Sources
Product pages, so reported: see `C:\Dev\Agentic\References\endroll`. What users say about breaks and
day reviews: [user opinions](user-opinions.md).
