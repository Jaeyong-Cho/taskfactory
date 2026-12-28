# Taskfactory

A general-purpose GUI for viewing the tasks held in Taskwarrior.

## Language

**Task**:
A single unit of work held in Taskwarrior. There is only one kind: a spec or a ticket is a **Task** carrying a tag, not a separate concept.
_Avoid_: Issue, ticket, todo, item

**Machine**:
A computer whose Taskwarrior the user can attach the app to: this computer or one reached over SSH, named in the configuration file or in `~/.ssh/config`.
_Avoid_: Host, remote

**Source**:
The one Taskwarrior installation whose **Tasks** the app shows at a time: that of the attached **Machine**.
_Avoid_: Backend, server, connection

**Context**:
A named filter that is active in the **Source** and narrows which **Tasks** are listed.
_Avoid_: Workspace, view, saved filter

**Timeline**:
A view that places **Tasks** on a time axis to show their past progress, plan and deadlines.
_Avoid_: Gantt, calendar, schedule

**Change**:
Something that happened to a **Task** and is worth telling the user: it was created, started, stopped, completed or deleted, gained an annotation, or its deadline moved.
_Avoid_: Event, update, activity

**Unseen**:
Said of a **Change** that the user has not yet acknowledged.
_Avoid_: Unread, new
