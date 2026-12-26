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
| Branch `feat/`, `fix/`, `refactor/` (or `perf/`, `test/`, `docs/`, `chore/`, `ci/`) from `develop` and commit there. | `.githooks/commit-msg` refuses commits on other branches. |
| Merge the work branch into `develop` locally, after `cargo test --release --locked` passes, then delete it. | Your judgment: CI does not build `develop`. |
| Release with `git push origin develop:release`, after raising the version in `Cargo.toml`. | CI `scripts/release-check.sh` refuses commits outside `develop` and versions already released. |
