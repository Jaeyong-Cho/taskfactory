# Access Taskwarrior through its CLI

The app reads tasks by running the `task` command and parsing its JSON export, even though the `taskchampion` Rust crate could open the database directly. Urgency, filters, contexts, `.taskrc` settings and hooks are implemented in Taskwarrior, not in TaskChampion, so going through the CLI keeps the GUI and the terminal in agreement. A command can also be run over SSH, which a local database handle cannot.

## Considered Options

- **`taskchampion` crate**: native Rust types and no process per call, but we would have to reimplement the features above and keep the crate's version compatible with the installed Taskwarrior.

## Consequences

`task export` differs from the terminal reports in ways the app must handle:

- It writes to the database when it generates recurring tasks, unless run with `rc.gc=0 rc.recurrence=0`.
- `task export next` keeps the report's `limit:page`, which truncates the list to 24 tasks without a terminal, unless `limit:0` is given.
- It ignores the active context.

`task export` cannot leave attributes out, and annotations make up most of its output. So the app exports only the tasks of the page it shows, and reads the order, dates, project and tags of all tasks from a text report whose column widths it fixes with `rc.` overrides.
