# Agent access

IsctCompanion includes a local Streamable HTTP MCP server. Open Settings →
AI assistants and turn on Let AI assistants on this computer connect. The
assistants found on the computer are listed below it; **Install** sets one up
(`apps/desktop/src-tauri/src/agent_clients`):

| Assistant      | What Install does                                                                                              | Then                |
| -------------- | -------------------------------------------------------------------------------------------------------------- | ------------------- |
| Claude Code    | runs its own `claude mcp add --scope user`                                                                     | start a new session |
| Codex          | adds the server to `~/.codex/config.toml`, which the command line, the ChatGPT app and the IDE extension share | restart it          |
| Claude Desktop | opens an extension (`.mcpb`) Claude asks the person about                                                      | confirm in Claude   |
| Cursor         | adds the server to `~/.cursor/mcp.json`                                                                        | restart it          |

Only the server's own entry is written. A file that cannot be read as what it
should be (a JSON file with comments, say) is left as it is, and Settings says
so. Installing again replaces an entry with an older address or token, and
**Remove** takes the entry out; Claude Desktop removes extensions in its own
settings. Claude Desktop starts local servers only as programs, so its
extension passes messages between it and the HTTP server; it runs on the
Node.js Claude ships and reads the token from the app's own file. A
development build installs itself as `isct-companion-dev`, beside the
installed app's entry.

Any other client registers the URL under Other assistants as an HTTP MCP
server:

```text
http://127.0.0.1:47832/mcp
```

Use **Copy token** there to configure Bearer authentication. Clients that
accept HTTP headers should send `Authorization: Bearer <access token>`.
The token stays on this device, outside exported data, and persists across app
restarts. Keep it private. Keep IsctCompanion open while using the server.

Calls use the desktop's existing Core service, with permission checked on every
call. The server listens only while Allow local agents is on: the token is
created the first time it is turned on, and turning it off stops the listener
(within a few seconds, or immediately from Settings). The server itself
speaks only HTTP, with no direct database mode; the command line `isctcomp`
([development guide](development.md#the-command-line)) is an entry of its own
and does not go through it. The server
binds only to loopback; authentication and Host/Origin checks protect the
endpoint. If the port is unavailable, Settings shows the error and the app
retries every few seconds, so the server starts once the port frees.
Local storage failures reach clients as a generic error; details stay in the
app's log.
The server contract is recorded in slotledger as `approach/mcp-local-server`.

## Tools

The server's `tools/list` is the reference. Every tool comes with its
description, an input schema that refuses unknown arguments, an output schema
and MCP hints, all from the agent tool registry in `app-core`.

To offer one more of the app's operations, add an entry to `OFFERS` in
`crates/app-core/src/agent/registry.rs`: the operation's name, where a caller
finds its arguments, and the type naming the fields of its answer an agent may
see. Its schema, hints and confirmation follow from the operation. To have a
tool show a place in the app, add a variant to `Presentation`
(`crates/app-core/src/presentation.rs`) and its case in
`apps/desktop/src/app/usePresentations.ts`.

Every answer is a JSON object, returned as text and as structured content. A
failure is an error result whose text is `{"code", "message"}`; `code` is one
of Core's stable error codes, such as `agent-disabled` or `invalid-input`.

Read tools carry `readOnlyHint`. Schedule, course and assignment reads use the
same database views as the app, including the person's own changes.

- `schedule(from, to)` answers what actually happens on each date, as the
  calendar draws it: holidays and replacement days applied, the person's
  cancellations, moved or edited sessions and exam or quiz marks applied,
  published exams merged, weekly personal events included. Cancelled classes
  stay in the answer, marked `cancelled`. Each session carries its own `key`.
- `today` answers today the same way, and counts classes as the app's Today
  does: classes, exams and quizzes held, cancelled ones left out; plus open
  and recently overdue assignments and the GPA summary.
- `exams(year, quarter)` lists every exam and quiz of a quarter from the
  unified exam list: the exam timetable with the person's corrections and
  links, and the sessions they marked. Entries without a time or a course are
  listed although the calendar cannot place them.
- `courses(year, quarter)` gives the quarter's weekly templates: courses with
  their meetings (and the dates and quarters each meeting is valid for) and
  weekly personal events. A template does not say what is held on a date;
  `schedule` does.
- `course` (one course with its LMS items, assignments and intensive dates),
  `search_catalog`, and the imported registration, grade, GPA, requirement and
  recommended-course records.
- `course_content(courseId)` is the course page: each LMS section with its
  text, files and announcements, and every class day with the lesson it is.
- `lecture_search(query, term)` finds the person's own courses, assignments
  and exams; `academic_year(year)` is the calendar with their changes applied.
- `materials_open(courseId, source)` gets a course file; `source` is the `url`
  of an item, an attachment, or a folder's or a ZIP's file. It answers with the
  path on this computer, and downloads the file from the LMS first when it is
  not there, with the app's own session and into the course folder. A file over
  the person's limit for automatic downloads is fetched only with `large`.
- `notes_list` gives the person's notes of some lessons, `notes_read` one with
  its text.
- `sync_status` says how fresh each source is and what keeps it from being
  read. `sync_refresh` reads the school data again, like the app's button.
- `campus_printer_status` answers what the app's printer setting shows: whose student
  ID print jobs bill, whether the printer answers on this network (one short
  connect to it, hence `openWorldHint`) and whether the system has the app's
  printer queue.

A stored plan or override Core cannot apply is left out of the computation
and listed under `problems` in `schedule` and `today`, so an answer is never
silently missing something; a schedule that cannot be computed at all is an
error, never an empty day.

Tools name the fields they return, so sync bookkeeping and screen-only details
(colours, grid positions) never reach a client, and school HTML (assignment
instructions, LMS pages) arrives as plain text. The server never exposes
credentials, usernames, cookies, sessions or cloud settings.

### School accounts

An agent can guide the person through signing in; the person enters
everything in the app's own form in Settings and presses Connect.

- `accounts_status` says whether each account is saved and signed in, how the
  last Connect ended, and how far the form is: which fields are filled,
  whether the OTP setup was read, how many Matrix cells were read and which
  ones (such as `B3`) to compare with the card. It carries no username,
  password, code, letter or image.
- `accounts_open(step)` brings the app forward at `science-account`,
  `otp-scan`, `otp-import`, `tokyo-tech-account` or `matrix-scan`; the scans
  turn the camera on. It returns at once; `accounts_status` follows the person.
- `accounts_reset_otp` has the app replace the school's OTP setup, after
  which the codes in the person's other authenticators stop working. The
  person signs in on the school's page.

The two that open the app ask the person before every call
(`anthropic/requiresUserInteraction`), and the reset is marked destructive.
The confirmation is the client's: the app shows none of its own, so a client
that ignores the marks can skip it.

Assignment tools work on the same workspace folders as the app, under the
course storage root chosen in Settings: `assignment(assignmentId)` reads one
assignment with its description, attachments and workspace;
`workspace_create(assignmentId)` has Core download the attachments (through
the app's school session), write `ASSIGNMENT.md` and an empty `submit/`, and
returns the absolute path, or the existing workspace as it is; and
`workspace_status(assignmentId)` lists what `submit/` holds with each file's
size and SHA-256. The agent writes the files to hand in into `submit/` itself.

Write tools change only the person's own data on this device. Most are the
app's own changes under their names in Core's operation registry, with the
arguments `isctcomp commit` takes: `mark_session`, `set_class_room`,
`edit_class_days`, `edit_exam`,
`link_exam`, `remove_exam`, `record_lesson`, `remove_lesson_mark`,
`set_assignment_mark`, `save_course`, `delete_course_batch`,
`set_course_on_timetable`, `save_calendar_exception`,
`delete_calendar_exception`, `save_intensive_schedule` and `copy_events`. So
are `materials_open`, the notes tools, `sync_status`, `accounts_status` and
`campus_printer_status`, with the arguments `isctcomp` takes. A change to a row
names it by the `id` and version a read gave, and is refused once the row
changed. The others speak of offerings, events and files by id:
the plan (`plan_add`, `plan_remove`), weekly personal events
(`weekly_event_create`, `weekly_event_update`, `weekly_event_delete`),
`notes_save`, `workspace_create` and `submission_prepare`. Tools that remove or
overwrite carry `destructiveHint`; those safe to repeat carry
`idempotentHint`. `plan_remove` removes the named draft from one quarter.
School timetable and enrollment records are read independently of the plan.

The app's settings, study profile, cloud sync, backup and reset are not
tools, nor are retrying a sign-in, deleting an account or showing a secret, and
neither is deleting a note. A test holds every operation to a tool or to an
explicit reason for omitting it.

Writes pass through the same validation and versioned store as the
application. Each write commits in one transaction, with access checked
again inside it, and records with a source are marked
`source.provider: "mcp"`. The app keeps no history of agent calls; the MCP
client shows its own.
The server returns the local result while cloud capture stays owned background
work. If the connection breaks before a reply, read the current state before
retrying a create.

### Application logs

- `application_logs({})` returns the latest 50 entries in the current app's
  redacted diagnostic ring. Pass `{"after":0,"limit":100}` to start at the oldest
  retained entry, then pass the returned `cursor` to continue. The limit is 1–100.

Availability follows the desktop agent access setting. The tool reads the same
log buffer as the application log in Settings.

In desktop development builds (`yarn desktop:dev` or `yarn desktop:build
--debug`), a React page crash appears here even with interaction tracing off.
Look for an `ERROR` entry with target `frontend` and a message starting with,
for example, `[home] page crashed` for Today. The entry's `at` is the timestamp.
The message includes the exception and the leading frames of its JavaScript
and React component stacks when available. Read it before restarting the app.
For clicks, IPC and other events leading up to a crash, start the dev server
with `VITE_INTERACTION_TRACE=1` before reproducing it.

## Handing work in to the LMS

Writing to the LMS needs a second switch under Allow local agents: **Allow
AI agents to write to LMS**, off by default and kept on this device only.
Core reads it on every LMS write call and again before each request that
changes the LMS, so turning it off stops a write that has not sent its save.
IsctCompanion never asks for confirmation itself
(`approach/mcp-local-server`): the MCP client does. The two LMS write
tools carry `destructiveHint`, `openWorldHint` and
`_meta["anthropic/requiresUserInteraction"] = true`, which Claude Code honours
even in bypass mode; Codex, Cursor and other clients follow their own
approval settings.

At this school every assignment has drafts off, so saving is submitting.
A write takes two steps:

1. `submission_prepare(assignmentId, action)` with `save` or `remove`.
   Nothing is sent. For a save, Core copies the files now in `submit/` into
   its own data folder by name, size and SHA-256 and reads the submission on
   the LMS. The answer is a `preparationId`, an `expiresAt` and a `summary`:
   the assignment title, the files with their size and SHA-256 prefix, what
   is added, replaced or removed on the LMS, and whether the person can still
   change or withdraw it afterwards (until the cut-off, while the assignment
   stays open, or never for a removal). A save that would replace a
   submission already on the LMS is refused with what it would replace. The
   same content against the same LMS state gives the same preparation.
2. `submission_save(preparationId, summary)` or
   `submission_remove(preparationId, summary)`, with the summary passed back
   unchanged. The client shows these arguments when it asks the person, and
   Core refuses any difference from the preparation (`submission-confirmation-mismatch`).

What Core guarantees, whatever the agent does:

- Only what was prepared is sent: the snapshot, never a later `submit/`.
  Files changed since the preparation (`submission-files-changed`), another
  signed-in account (`submission-account-changed`) or a submission changed on
  the LMS in the meantime (`submission-remote-conflict`) are refused before
  anything is sent.
- One write per account and assignment at a time. While one is running or
  its outcome is unknown, other writes are refused (`submission-in-progress`,
  `submission-outcome-unknown`).
- Idempotency is Core's: it derives the write's identity from the account,
  assignment, attempt, action and snapshot, so the same call again answers
  with the same operation instead of writing twice.
- Every write is read back from the LMS, through Core's `PlanEngine` like
  every other LMS read. `succeeded` means the LMS holds the snapshot under
  the same account and attempt: Core downloads the submitted files and
  compares their SHA-256 with the snapshot; the same names and sizes alone
  prove nothing. A LMS holding something else is `failed`, with a code such
  as `submission-rejected` or `submission-mismatch`.
- A write whose answer was lost is `outcome_unknown`. Core settles it only by
  reading the LMS: right away, then on a schedule that grows from 30 seconds
  to 6 hours, also after a restart. Time alone never settles it; until a read
  shows what the LMS did, it keeps refusing other writes to the assignment.
  It is never sent again; executing again after it failed is a new write,
  which the client confirms again.
- The account is fixed when the write is prepared: one permit spans the last
  read, the upload and the save, and a sign-out or another account since
  refuses it (`submission-identity-changed`).
- A settled write queues its assignment to be read again, past any refresh
  that started before the write.
- A write that has been sent is never reported undone by a local cancel.

`submission_status(operationId)` answers with a write's state from Core's own
record at once; an unknown one is read on Core's schedule. Only individual file assignments are
supported; online text, drafts, submission statements, group work, timed
assignments, ZIP hand-ins and file types named by group are refused with
`submission-unsupported` and the reason. Operation records and snapshots stay
on this device, outside backups and cloud sync, in their own store
generation; Core's daily maintenance removes expired records and the
snapshots nothing names any more. The contract is recorded in slotledger as
`approach/lms-submission-contract`.
