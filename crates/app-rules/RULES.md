# Rule choices in app-rules

Some domain rules have to pick one outcome where several look reasonable.
This file explains those choices with examples, so a reader can see the intended
outcome in a concrete case and why the alternative was not taken.

The project's slotledger decisions are the authority. Each entry names its
decision id; read it with `npx slotledger status` or the slotledger MCP
`brief({ query: "<id>" })`. When this file and slotledger disagree,
slotledger is right: correct this file in the same change that notices it.

## Class sessions

The person's changes are records, each with its own id, naming the lesson
they change (a published one by its slot, or one the person added); what the
person says about a lesson is each field from the record that wrote it last
(decision `ftq4h5`). Two records never compete for a slot as a key.

Code: `src/schedule/session_diff/` (the resolver and the stored record), `src/schedule/occurrence/lessons/` (the agenda's reading, writes and the old format's conversion).

### Finding a lesson again: keys, reads and writes

Decision: `ftq4h5`. Code: `src/schedule/occurrence/lessons/mod.rs`.

- A weekly session's key names its course, its time and its date
  (`<course>-weekly-0850-1030-2026-04-13`); a lesson the person added is
  `<course>-extra-<start>-<end>-<date>`. A form opened on a session still
  names that lesson after the course's meetings are reordered or a meeting
  is added before it. A key no longer drawn is refused, never re-aimed.
- A course is read over the date asked for and every date the person's
  changes join to it. A lesson moved from the 13th to the 20th is decided on
  one input whichever day is read, so a move onto a session that takes place
  waits on both days instead of vanishing from both.
- Every write finds its lesson through the agenda's own reading: the key a
  block is drawn under leads to the lesson as the person's records name it,
  also when the published time shifted under them (08:50 to 09:00) or two
  devices recorded the same added lesson.
- A value goes to the record whose value of that field shows; a clear goes
  to every record of the lesson that holds the field. Unmarking a quiz one
  device recorded clears it there, even if another device's later record of
  the lesson holds only its room.

Why the key holds the time and not the meeting's position: the position
changes when the school or the person reorders meetings, and a change aimed
by it lands on another lesson without any error.

### Changes that wait for the person

Decisions: `xk9bq6`, `ayt6ap`. Code: `src/schedule/occurrence/lessons/review.rs`.

A change is never moved onto another lesson for the person. When its
published lesson is gone or ambiguous, its move lands on a session that takes
place, or the school changed a field the person had set, the record stays as
it is and the change is listed (`WorkspaceQuery::SessionReviews`) with the
lesson there now, its neighbours, the lessons it may belong to and the
nearest of them. The person follows or keeps a field, attaches the change to
a candidate, keeps it as a lesson of their own, or discards it
(`WorkspaceIntent::DecideSession`); a decision on a review that changed
since it was read is refused.

Example: the person marks Monday's 08:50 class as a quiz, and the school then
moves the class to 10:45. Nothing overlaps, so the 10:45 class shows as a
class and the quiz waits in the list with 10:45 suggested. Attaching it there
puts the quiz on the 10:45 class, and the list is empty again.

- A lesson the person chooses for a change becomes the record's own target:
  from then on the record names that lesson, so a lesson the school later
  publishes where the change was first made is another lesson, shown as
  published, and nothing is asked again. The record keeps its id and write
  history and only its target changes, so a quiz another device marked on
  it offline goes with it. Keeping a change as the person's own lesson goes
  through the same check as adding one there, so it never replaces a lesson
  they already added.
- A choice decides with the lesson what it makes of it: whether the lesson
  is the person's own, its time, its neighbours, and each field the change
  held or now holds, rebased on the lesson chosen. Each of these is written
  with the choice even where its value stays, so two devices choosing
  differently for one change merge into the choice made last, whole: never
  its lesson with a room the other choice rebased or cleared. Whether the
  lesson is the person's own goes to every record of the change, so each
  stays readable with its new target. A field the change never held stays
  with whoever wrote it.
- A review offers only the lessons its decision accepts, read from the same
  layer, and suggests one only among them: a class two changes both name is
  offered to neither.
- Where a change shows the lesson (`Base::shown`), a marked exam's own date,
  time and room included, is what collisions test, what a review shows and
  what its candidates are ranked by, so the one suggested is one the change
  can go to.
- A review looks for candidates between the lessons that were either side
  of the change when it was made, for a lesson gone, a move onto a class
  that takes place, and a lesson more than one change claims alike. A side
  recorded as none was the term's edge; one whose lesson is gone since keeps
  the search on the change's own day.
- A write and the review list read the course's whole term: the lessons
  either side of a change are kept when it is made, and a class moved to
  another day is found between them. A day's agenda reads only the dates
  its changes join.

The room form returns the room it showed (`ClassRoom::seen`) and the save
sends it back, so a room the school changes while the form is open is the
person's to decide instead of silently theirs.

### One course, one time slot, one state

Decision: `kgtded`.

Records for the same course on the same day whose times overlap are one slot,
with one state: class, quiz, exam or cancelled.

- Every source's periods are first converted to minutes with the person's
  teaching clock. Slots are compared by overlap, not by an equal key. An exam
  timetable row at 13:30–15:00 and a weekly class in periods 5–6 are the same
  slot.
- Overlap groups transitively: if A overlaps B and B overlaps C, all three
  are one slot.
- Within a slot, published sources are combined by their priority. Rows one
  source gives over one time are one lesson whose time spans them all: the
  catalog lists プログラミング創造演習 on Mondays as 5–8 and 7–8 in M-156,
  which is one session in periods 5–8. Where such rows state a field
  differently, the lesson still shows, with the first row's value, and the
  field is left for the person to settle; a lesson is never hidden for it.
- The resolver keeps the invariant when it reads. Writes do not clear other
  edits in the same slot.

### Moving a session onto another one of the same course

Decision: `kgtded`. Code: `Base::collisions` in `resolve.rs`.

A move, or an exam date change, can land on a time where the course already
has a session. What happens depends on whether that session takes place.

| Session already at the destination | Result |
| --- | --- |
| None | The moved session shows there. |
| Cancelled by the school (exam period, closure day) | The moved session takes the slot. No prompt. |
| Cancelled or hidden by the person | The moved session takes the slot. No prompt. |
| Takes place | A collision for the person to resolve. Both edits are kept; neither wins by traversal order. |

The session that gives way is not shown, so the slot still has one state.

Example: a course has an extra date on Monday 8 February that the person
marks as the exam, and moves the exam to Thursday 4 February. On the 4th the
weekly class is cancelled because of the exam period. The exam takes the
15:25 slot on the 4th, and the cancelled class is not shown beside it.

Why not prompt on every overlap: a cancelled session carries nothing the
person could lose, and a prompt there would block the most common move,
putting an exam into a week the school has cleared for exams.

### Reading the old format into the layers

Decisions: `j3nsh5`, `7crxyp`. Code: `src/schedule/occurrence/lessons/legacy.rs`.

The store converts the old format to records once; until it has (a copy
merged a moment ago), a read lays the old records under the records. The old
session changes (`scheduleOverrides`) and added class dates (`extraClasses`)
are read into the person's layer, and the weekly timetable, intensive days and exam timetable
into the published layers. What a day shows is what the layers give when they
are stacked; no rule is added to reproduce how the agenda drew these records
before.

| Stored records | Read as |
| --- | --- |
| A date added on a day the calendar cancelled the class | That session marked as running |
| A session moved to another day | It takes place there: a cancellation by the calendar or the exam timetable belongs to its own day |
| A session given another time or room on the same day | Still cancelled, if its day cancels it |
| An exam timetable row for the course that day | The course's weekly sessions at other times are cancelled, and stay in the calendar; only the person's mark makes one run |
| A date added where the person moved the session away | A lesson of the person's own, beside the moved one |
| A date added where the person moved another session to | A lesson of the person's own; the two in one slot wait for the person |
| A weekly session marked as running on a day teaching another weekday's timetable | A lesson of the person's own at its usual time and room: the published layer draws no session for the mark |
| A date added over a session, then moved away itself | The one session the two make moves with it |
| Several records on one slot | Applied in the order they were saved, so each field holds the latest saved value, as synced records do |

Why a room change does not make a replaced session run: the person changed
its room, not its state. The state is a field of its own, and the published
value of a field the person did not change stands.

Example: on Monday 8 February an exam-period cancellation and a date the
person added share 15:25. The person marks the added date as the exam and
moves it to Thursday 4 February. Both records belong to one session, so
nothing is left on the 8th, and the 4th shows the exam alone.

An old change names a weekly session by its meeting's position and does not
say when the session was published. It is placed where the old format shows
it: the meeting at that position now. If a meeting was put before it since,
the old format already showed the change on the new first meeting, and the
conversion keeps it there rather than guess another; it moves nothing the
person sees. A change no session takes stays as it is and is tried again.

Converting is no edit of the person's. A converted record's id comes from the
old rows it holds alone (a lesson the person added from its added date), never
from the timetable a device converts it with, and each of its fields keeps the
time the person wrote it in its old row (the row's edit time where it kept
none), so every device and every copy that converts the same old change makes
the same record: an edit another device made to it since, or its removal,
stays the later. A field the person cleared in the old row keeps when they
cleared it, and an old change they deleted, or an added date they took out,
before converting becomes a removed record of the same id, so another device's
older copy does not bring it back. An old row the conversion retires is marked
`converted`, so its removal is not taken for the person's. Each course is read
over its whole term, so a converted change knows the lessons either side of
it, as one made now does.

Example: two devices hold an old cancellation of Monday's class. On one, still
on the old version, the person takes it back and later updates; the other
updates after. The second device's cancellation converts to the record the
first already holds as removed, and the class runs on both.
