# Taskfactory

A general-purpose GUI for viewing the tasks held in Taskwarrior.

## Language

**Task**:
A single unit of work held in Taskwarrior. There is only one kind: a spec or a ticket is a **Task** carrying a tag, not a separate concept.
_Avoid_: Issue, ticket, todo, item

**Source**:
The one Taskwarrior installation whose **Tasks** the app shows, either on this computer or on another reached over SSH.
_Avoid_: Backend, server, connection

**Context**:
A named filter that is active in the **Source** and narrows which **Tasks** are listed.
_Avoid_: Workspace, view, saved filter
