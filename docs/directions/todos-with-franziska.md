# To-dos

Adopted 2026-12-27 as R80 and R81 (M10). It replaces the first proposal in this file, where Franziska
owned the only list and Endroll got a dated copy.

## Now
Endroll has a small to-do list of its own, useful without any agent, and does no synchronizing. An
agent reads, adds and changes items over the connection and decides what to bring into its own list.

Why the change: with the first proposal Endroll had no to-dos without Franziska. What stays from it is
the direction of the connection: Endroll serves, the agent calls (verified in both repositories).

## The cost
An item can exist in both lists. So each item carries a lasting id, the time of its last change, an
optional reference to the agent's own item, and stays visible to agents after deletion. An agent can
ask what changed since it last looked. Which side wins when both changed is the agent's rule.

## Keeping it small
Applications with their own list are asked for ever more: due dates, subtasks, boards. Planning belongs
to the agent. Endroll's items have a title, a note, a project and an order; a timer or a
[session](focus-sessions.md) starts from one, and one can be a goal of a session.

| Fact | Owner |
|---|---|
| Items added in Endroll | Endroll |
| Items added at Franziska, due dates, planning | Franziska |
| Time spent, per item | Endroll |
