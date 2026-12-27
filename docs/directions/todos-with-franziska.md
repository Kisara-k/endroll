# To-dos with Franziska

Proposed by the owner, 2026-12-27, who thought the outside agent rather than Endroll should handle
the synchronization and asked for that to be checked. Status: possible direction, not adopted
([README](README.md)).

## Finding: the owner's thought holds
Franziska should own the to-dos and do all the synchronizing. Endroll should only offer functions
for it and never call her.

Why (all verified in both repositories, 2026-12-27):
- **She already has the list.** Franziska Studio calls its `tasks` module the authoritative task list,
  with priority, due and planned date, estimate, project, goal and subtasks. Endroll has none.
- **The connection runs one way.** Endroll serves functions and she calls them; she serves nothing
  Endroll could call, and she can start Endroll when it is closed.
- **It keeps Endroll independent.** It works the same without her, and any other connected agent
  could do the same job.

| Alternative | Why not |
|---|---|
| Endroll owns the to-dos | Moves a working feature out of the application that plans the day |
| Both keep a list, synchronized both ways | Conflicts, deletions and duplicates to resolve, for one user on one computer |
| Endroll fetches from her | She would need a server, and Endroll would depend on her |

## Who holds what

| Fact | Owner | The other one gets |
|---|---|---|
| To-do: title, due date, done or not | Franziska | a short list of today's to-dos |
| Time spent | Endroll | totals per to-do |
| Project names | each its own | matched by name |

## Steps, smallest first
1. **Nothing new in Endroll.** She starts the timer with the to-do's title and project, which the
   connection already allows, and reads the entries back. Matching is by title, so it breaks when a
   to-do is renamed.
2. **A reference on entries.** An entry can carry the to-do's id and where it comes from. Time per
   to-do becomes exact, and she can compare it with her estimate.
3. **Today's to-dos in Endroll.** She hands over a short list; the user picks one to start a timer or
   a [focus session](focus-sessions.md). It is a copy that says when it was updated. Ticking one off
   is kept as a note that she collects and applies, so the list still has one owner.

Proposed: try step 1 before building anything, then step 2. Step 3 only if picking to-dos inside
Endroll turns out to be missed.

## Points to settle
- Should external to-do services ever come in? If so, through Franziska, for the same reasons; her
  specification excludes other external integrations today.
- Steps 2 and 3 need work in her repository as well.
