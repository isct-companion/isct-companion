# Rule choices in app-rules

Some domain rules have to pick one outcome where several look reasonable.
This file explains those choices with examples, so a reader can see the intended
outcome in a concrete case and why the alternative was not taken.

The project's slotledger decisions are the authority. Each entry names its
decision id; read it with `npx slotledger status` or the slotledger MCP
`brief({ query: "<id>" })`. When this file and slotledger disagree,
slotledger is right: correct this file in the same change that notices it.

## Class sessions

Code: `src/merge/session_diff/`.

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
- Within a slot, published sources are combined by their priority. Records
  that cannot be combined make the slot ambiguous; array order never picks
  one.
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
into the published layers. Where the old records allowed two readings, the
reader picks the one that never hides a class:

| Stored records | Read as |
| --- | --- |
| A date added on a day the calendar cancelled the class | That session marked as running, drawn under the added date's key |
| A session moved to another day | It takes place there, whatever cancelled it on its own day |
| An exam timetable row for the course that day | It replaces the course's weekly sessions at other times; one the person moved, re-roomed or marked as running stays beside it |
| A date added where the person moved the session away | A class of its own on that date |
| A date added over a session, then moved away itself | The one session the two make moves with it |
| Several records on one slot | Applied in turn: cancelled ones first, then the ones that run, each kind oldest first; the slot is drawn under the last one's key |

Example: on Monday 8 February an exam-period cancellation and a date the
person added share 15:25. The person marks the added date as the exam and
moves it to Thursday 4 February. Both records belong to one session, so
nothing is left on the 8th, and the 4th shows the exam alone.
