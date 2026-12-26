## Agent skills

### Issue tracker

Specs and tickets live in Taskwarrior under the project `taskfactory`. Triage labels are tags. See `docs/agents/issue-tracker.md`.

## Rules

Every task has a ticket, including small fixes and CI changes. The checks are in `scripts/ticket-gate.sh`.

| Rule | Enforced by |
| --- | --- |
| Check the open tickets before starting a task | `SessionStart` hook prints them. Matching the task to an existing ticket is your judgment. |
| Start the matching ticket, or create one and start it, before working | `PreToolUse` hook refuses edits while no ticket is started. `.githooks/commit-msg` and the CI job `tickets` require a `Ticket: <uuid>` trailer. |
| Close the ticket when its work is finished | `Stop` hook asks when a committed ticket is still started. |
