# Freefall protocol

`freefall-protocol.v1.json` is the client-brain wire contract as JSON Schema
(draft 2020-12). One WebSocket per session at `ws://127.0.0.1:8765/v1/session`.
Each text frame is one JSON envelope `{type, id, session, ts, data}` and
validates against the schema; binary frames carry media with a 13-byte header
(`x-media`).

## What the file holds

- `$defs/Envelope`: the envelope, the list of event types, and which `data`
  schema each type uses. Brain frames always carry `id`, `session` and `ts`.
- One `$defs` entry per payload, with `x-events` (the event names that use it),
  `x-direction` (`client-to-brain` or `brain-to-client`), `x-swift` (the
  Swift type), `x-capability` (only clients that name this capability send or
  get the event; the others need not know it) and `examples`.
- `x-media`, `x-modes` (`dry-run` is the default), `x-capabilities`,
  `x-client-errors` and `x-observed-via`: the enumerations clients share.
- `x-draw`: drawing on screen (shapes, ink, the answer card): the lines, options,
  limits and user controls. The macOS client and the Windows app implement it;
  a client without an overlay does not send the `draw` capability.
- `x-system`: `system ...` lines (volume, windows, screenshot, timers, power):
  the lines, which of them ask the user first, and what the client answers.

Unknown fields are rejected (`additionalProperties: false`), so a field added
on one side and not here fails the tests.

## Who checks it

| Implementation | Test |
|---|---|
| Python brain | `tests/test_protocol_spec.py`: the events the brain receives and emits match the spec, emitted keyword fields are known, every frame of a fake dry-run session validates, the media header and modes match |
| Swift client | `tests/test_protocol_spec.py` reads `Protocol.swift` (events, fields, JSON types, what may be null); `ProtocolSpecTests.swift` decodes every example into the Swift types |
| Rust clients | `clients/core/tests/spec.rs`: events, media header, modes, client payload keys, brain examples parse |
| Rust brain | `clients/protocol/tests/spec.rs`: every client example decodes for each of its events, every payload accepts all of its schema's properties and rejects unknown ones |

`make test-protocol` runs all four.

## Changing the protocol

1. Edit the schema first, with an example for any new payload.
2. Update the brain, the Swift client and `clients/protocol/src/` (`lib.rs`
   for the clients, `brain.rs` for what the brain receives).
3. `make test-protocol`. A new optional field keeps v1; removing or renaming a
   field, or changing what a field means, needs v2 at a new path.

## Rules every client keeps

- Dry-run is the default mode: plan every event, post nothing.
- Guide mode never acts: the client itself refuses every input-posting line
  (click, press, type, element lines) in a guide session, whatever the brain sends.
- `session.create.platform` (`macos`, `windows`, `linux`; absent: the brain
  assumes its own OS) tells the brain which keyboard to plan for: ctrl
  shortcuts on Windows and Linux, where `cmd` is the Windows or Super key.
- Full-screen capture is the default; Private mode binds to one app instance
  (pid plus start time) and fails closed (no window, no frame; a foreign frame
  or a reused pid stops capture for good).
- Accessibility reads only the bound target, or without one the app worked in
  (see below). Secure text fields and everything under them are never read or
  listed. In Private mode another app's name never goes to the brain
  (`client.state.frontmost_app` is the target's name or null).
- Esc twice stops everything (`computer.input.nack` with scope `escape`). A client
  that draws clears its drawings on one Esc and says so (`draw.event` cleared).
- Drawings never post input and are never drawn over a password field.
- A client without UI denies every `confirm.request`.
- Text of a document or a selection (`text.read`) is read only when the brain
  asks, for a request the user made, and never from a password field. In
  Private mode only from the target app.
- The brain listens on loopback only unless the user opts into a remote brain.

## What a client can do beyond v1

A client names these in `session.create.capabilities`. The brain sends what
needs one only to a client that named it, so older clients and older brains
keep working.

| Capability | What changes |
|---|---|
| `open` | The client runs `open "NAME"` lines: an installed app, a folder, an `http(s)` address or a `mailto:` draft. `open_not_found` means nothing was opened; for a name that is also a website the brain then opens its address. `observed.open` says what it opened, `observed.opened_app` the app's name. Answer once its window is there (bounded): what is typed next goes to it. The macOS app runs these lines without naming the capability. |
| `system` | The client runs `system ...` lines (`x-system`). |
| `ax.follow` | Without `target_app` the client sends `ax.elements` tables of the app worked in, each with `app`, and reports that app as `client.state.frontmost_app`. Nothing else about the session becomes Private: no routines, no pointer lane, no scripted model. |
| `text.read` | The client answers `text.query` with `text.result`: what the user selected, or the text of the document in front. `text` is null when there is none. |

What the brain makes of them without a planning model (`src/freefall/phrases.py`,
`src/freefall/text_tools.py`):

- "mute", "open Notepad and type hello", "search for cats" are matched by the
  brain and run as ordinary lines, one after the other. The last of the task's
  `notes` is the result in a few words ("Volume 40 %", "Opened Notepad"), from
  `observed.text` when the client sent one. The time, the date and the battery
  also come as `say`. What did not run ends the task `stopped` with an `error`
  of code `instant`, whose message is a sentence for the user.
- "Summarize this page" and the like are answered from `text.query`: the
  selection, else the document. The answer is `answer "..." @text`, sent again
  with more text about every second while the model writes; each replaces the
  card before. Code `text` means there was nothing to read.

A focus report counts only when it comes 1.2 s or more after the last line
that moved focus and names that line in `ax_focus.after_cmd`. Send
`client.state` again then, also when nothing changed: without a report that
counts, the user is asked before Enter, Space or text with a space.

## Saved routines

A client that owns local routines advertises `routines` in `session.create`.
Wait for `session.created.routines == true` before sending `routines.set`.
That message replaces the named plans in this session only. An empty list
clears them. Registration never starts a task or reads another client's files.

In Private mode, the last `task.updated` for a successful, user-started
planner task can include a `routine` candidate. Offer it for review before
saving. A done status alone is insufficient. Each step names a role and
label, or explicitly returns control to the planner. A search step references
a one-based word in the original request. No element numbers, coordinates,
field values or raw typing commands belong in a routine. A single left click
can become a press on the named element under it. For other gestures the
element, when known, is only a hint for the planner.

The user can type or say `run <name>` in the same target app. An explicit Run
button sets `input.text.append.routine_only` to reject a missing routine
instead of treating the stale name as a new request. A unique,
enabled target in the current table goes through normal safety checks,
confirmation and client acknowledgment. An unresolved step passes the
original request and progress to the configured planner. A denial, a stop
or an uncertain acknowledgment ends the run. Guide never acts. Clients
without this capability keep the ordinary task flow.
