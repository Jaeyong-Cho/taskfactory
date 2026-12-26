#!/bin/bash
# Enforces the ticket lifecycle in docs/agents/issue-tracker.md.
# Called by .claude/settings.json, .githooks/commit-msg and CI.
set -euo pipefail

# Commits up to this one predate the `Ticket:` trailer.
BASELINE=cf5c716

tickets() { # tickets <filter>...: open tickets of this repo as JSON
  task rc.verbose=nothing rc.context= \
    '(project.is:taskfactory or project:taskfactory.)' status:pending "$@" export
}

START='Look for a matching open ticket: scripts/ticket-gate.sh list
Start it: task rc.confirmation=off <uuid> start
If there is none, create one first (see Create in docs/agents/issue-tracker.md).'

case "${1:-}" in
list) # SessionStart hook
  git config core.hooksPath .githooks
  echo 'Open tickets (uuid, state, tags, project, title). Check these before starting any work:'
  tickets | jq -r 'sort_by(.start == null)[]
    | [.uuid[0:8], (if .start then "STARTED" else "-" end), (.tags // [] | join(",")), .project, .description]
    | join("  ")'
  ;;

edit) # PreToolUse hook: exit 2 refuses the edit
  file=$(jq -r '.tool_input.file_path // .tool_input.notebook_path')
  [[ $file == "$CLAUDE_PROJECT_DIR"/* ]] || exit 0
  active=$(tickets +ACTIVE | jq length) || active=0
  if [[ $active == 0 ]]; then
    printf 'No taskfactory ticket is started, so %s cannot be edited.\n%s\n' "$file" "$START" >&2
    exit 2
  fi
  ;;

commit-msg) # git hook: the commit names a started ticket
  git rev-parse -q --verify MERGE_HEAD >/dev/null && exit 0
  id=$(git interpret-trailers --parse "$2" | sed -n 's/^Ticket: *//p' | head -1)
  if [[ ! $id =~ ^[0-9a-f]{8}(-[0-9a-f-]{27})?$ ]]; then
    printf 'The commit message needs a trailer naming its ticket, such as "Ticket: 1d02b8e3".\n%s\n' "$START" >&2
    exit 1
  fi
  if [[ $(tickets +ACTIVE "uuid:$id" | jq length) != 1 ]]; then
    printf 'Ticket %s is not a started taskfactory ticket.\n%s\n' "$id" "$START" >&2
    exit 1
  fi
  ;;

history) # CI: every commit since the baseline names a ticket
  missing=$(git log --no-merges --format='%h %s%x09%(trailers:key=Ticket,valueonly,separator=%x2C)' \
    "${2:-$BASELINE..HEAD}" | awk -F'\t' '$2 == "" { print $1 }')
  if [[ -n $missing ]]; then
    printf 'These commits have no "Ticket: <uuid>" trailer. Reword them to name their ticket:\n%s\n' "$missing" >&2
    exit 1
  fi
  ;;

*)
  echo 'usage: ticket-gate.sh list | edit | commit-msg <file> | history [<range>]' >&2
  exit 64
  ;;
esac
