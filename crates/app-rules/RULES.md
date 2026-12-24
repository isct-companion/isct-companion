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

Code: `src/schedule/session_diff/` (the person's layer is stored and synced by `src/merge/session_diff/`).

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

### Reading today's stored records into the layers

Decision: `j3nsh5`. Code: `src/schedule/occurrence/layered.rs`.

Until the storage changes shape, the stored session changes
(`scheduleOverrides`) and added class dates (`extraClasses`) are read into the
person's layer, and the weekly timetable, intensive days and exam timetable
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
| A date added over a session, then moved away itself | The one session the two make moves with it |
| Several records on one slot | Applied in the order they were saved, so each field holds the latest saved value, as synced records do |

Why a room change does not make a replaced session run: the person changed
its room, not its state. The state is a field of its own, and the published
value of a field the person did not change stands.

Example: on Monday 8 February an exam-period cancellation and a date the
person added share 15:25. The person marks the added date as the exam and
moves it to Thursday 4 February. Both records belong to one session, so
nothing is left on the 8th, and the 4th shows the exam alone.
