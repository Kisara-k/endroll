# Independent review

A review by someone other than the author, with fresh context: a separate session or agent, or a
person. It checks the work against the specification, so it is cheaper to find problems before they are
built on. Use it for a finished milestone, an architectural or public-interface change, or
security-sensitive code; not for routine edits. It is optional: nothing here requires a review, or a
model-run reviewer, before a commit or a merge.

## Protocol

1. **Inputs** (give the reviewer these, not the author's conversation): [../SPEC.md](../SPEC.md) with
   the acceptance criteria in scope, [../ARCHITECTURE.md](../ARCHITECTURE.md), the diff range or
   commit, and the Verify command from [../DEVELOPMENT.md](../DEVELOPMENT.md).
2. **Method**: re-run the checks yourself; do not accept the author's reported results. Read the
   change against the architecture's component responsibilities and dependency rules. Look for missing
   or weak tests, unhandled failures, security and data-handling problems, and behavior the specification
   does not cover.
3. **Report** as `YYYY-MM-DD-<slug>.md` in this folder:
   - Scope: what was reviewed (commit range, criteria ids) and what was not.
   - Method: commands run and results, each labeled verified (observed) or reported (read from a
     document).
   - Findings: id, severity (`blocker`, `major`, `minor`), evidence (`path:line` or command output),
     suggested fix.
   - Acceptance criteria re-verified: criterion id and pass or fail.
   - Verdict: `accept`, `accept with changes`, or `reject`.
4. **Follow-up**: blockers and majors become tasks in [../PLAN.md](../PLAN.md); resolutions are
   appended to the report as dated lines, never by deleting findings. A lasting decision that comes
   out of the review is written as a history record. An acceptance criterion may be ticked in SPEC.md
   on the strength of a review only if the report shows the check was re-run.
