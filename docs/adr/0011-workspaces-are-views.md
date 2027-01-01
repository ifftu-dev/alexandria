# 0011. Workspaces change what people see, never what they may do

Status: active
Date: 2027-01-01

## Context

The app grows by whole areas: teaching, family oversight, hiring, and later research. Most people need one or two of them. Today a person declares a role, switches the whole app between learner, instructor and guardian modes, and route guards read the mode. That makes a display choice look like a right, forces a teacher who also learns to keep switching, and shows everyone more than they use.

App stores constrain the alternative. Apple's guideline 2.5.2 and Google Play's rules forbid downloading native code, and both reject apps that reveal hidden features after review.

## Decision

Areas of the app are **workspaces**: built-in views that a person adds or removes on each device.

| Aspect | Choice |
|---|---|
| Authority | A workspace is never a permission. The backend decides from facts: course ownership, a staff grant, an activated guardian link, age. Code that checks whether someone may act never reads the workspace setting. |
| Delivery | Every workspace is compiled into the app and free. Only resources (screens of plugins, models, media) download. Nothing is switched on remotely. |
| Default | Learn is always present. Everything else is added by the person, or offered when an invitation or link leads there. Nothing is added silently. |
| Taking part | One task never needs a workspace. An invited reviewer, panelist or teaching assistant opens the task from its link or notification. |
| Removing | Removing a workspace hides its menu. It deletes nothing, blocks nothing and drops no obligation: notifications keep arriving and open their screens. |
| Ownership | Every screen and navigation entry names its workspace or `core`. CI fails when one does not. |
| New features | A spec for a substantial feature answers the questions in [issue-tracker.md](../agents/issue-tracker.md#questions-every-feature-answers). |

## Consequences

- Hiding Teach cannot cost a teacher access to their students' work, and a modified or misread setting cannot grant anything.
- The installed app contains code a person may never use. Size is held by a limit in CI instead ([app-size-and-background-spec.md](../app-size-and-background-spec.md)).
- Third-party workspaces are not possible in this design. Plugins remain the way to extend the app, inside their sandbox.
- Screens that leaned on the mode guard must say what right they need.
