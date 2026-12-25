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

### The states, and what each does

Three premises decide every case below. The latest write across devices is
what is true. The school and the subscriptions mostly come to what the person
already knows, so where they differ the person decides. And the person's
changes are kept to the fewest: one the school comes to agree with stops
mattering, silently.

**One device: a field.** A change keeps the value the lesson had when the
person changed it (the base) beside the person's own.

| The published value now | Result | Test |
| --- | --- | --- |
| The base | The person's value shows; nothing waits | `concurrent_publication_only_reviews_the_touched_field_and_rechecks_the_answer` |
| The person's value | Agreement: it shows, nothing waits | same |
| Neither | The field waits for the person (`Fields`) | same; `a_room_the_school_changes_under_the_persons_is_flagged` |

Agreement is read, never written: the person's value stays stored, and a
later published value that differs from both waits for them again.

**One device: a lesson.**

| The person's change | The school since | Result | Test |
| --- | --- | --- | --- |
| A move | Moved the lesson to the same place | Agreement | `equal_moves_are_quiet_but_overlapping_replacements_and_competing_moves_need_a_choice` |
| A removal | Removed it too, nothing near to take its place | Agreement | `a_converted_removal_the_school_also_made_waits_for_nothing` |
| A lesson of their own | Published the same lesson | The published one shows | `a_lesson_the_school_publishes_where_the_person_added_it_is_one_lesson` |
| Any | Took the lesson away | Waits, with the lessons it may belong to (`Missing`) | `a_mark_whose_lesson_moved_away_waits_until_the_person_attaches_it` |
| A move | Onto a lesson that takes place | Both wait (`Occupied`) | `equal_moves_are_quiet_but_overlapping_replacements_and_competing_moves_need_a_choice` |
| A move | Onto one that does not take place | The move takes its slot | `a_course_has_one_session_per_slot_in_one_state` |
| Two changes | Merged their lessons into one | Each waits (`Ambiguous`) | `a_change_of_two_classes_merged_into_one_can_be_attached_elsewhere` |
| None | States one field two ways | The lesson shows, flagged (`Unsettled`, not listed) | `a_weekly_meeting_and_an_intensive_day_disagreeing_show_one_flagged_lesson` |

A lesson of the person's own is there while a record says they added it:
what another record holds of it alone says nothing once that one is gone.

**Two devices, offline of each other.** Each field merges by its later write;
a removal is a write.

| One device | The other | Result | Test |
| --- | --- | --- | --- |
| A field | Another field | Both hold | `first_changes_of_one_lesson_on_two_devices_both_show` |
| A field | The same field | The later holds | `three_devices_keep_independent_changes_and_one_atomic_time_in_every_order` |
| Removes the change | A later field | The change is back, with that field | `a_newer_mark_brings_back_a_change_removed_on_another_device` |
| A field, then clears the last one | An earlier field | The change is gone | `clearing_the_last_field_after_an_offline_quiz_removes_the_change` |
| Chooses a lesson for a change | Chooses another, later | The later choice, whole | `two_devices_choosing_lessons_for_one_change_keep_the_newer_choice`, `a_later_attachment_*` |
| Chooses a lesson | A field the change never held | Both hold | `a_quiz_marked_offline_follows_the_change_to_the_lesson_chosen` |
| A choice, on a change of two records | Another choice | Every record readable, the later choice whole | `a_change_in_two_records_*` |

**The old format, converted.** Every old input becomes the record it says on
its own, the same on every device. Where no two edits contradict each other,
when and in what order devices convert makes no difference: converting each
copy and merging them is converting the merged copy. So nothing the
conversion works out counts as an edit: a lesson it places a change on never
brings a removed change back, and an edit of a field never moves the change
to another lesson.

| Old input | Converted | Test |
| --- | --- | --- |
| A change, on one device or several, over any timetable | One record, its id from the old row alone | `one_old_change_converted_over_two_timetables_*` |
| A field cleared in the old version | Cleared, as of then | `a_cancellation_cleared_before_converting_stays_cleared` |
| A change deleted in the old version | A removed record | `a_cancellation_deleted_before_converting_stays_deleted` |
| A change converted later elsewhere, after a newer edit | The newer edit holds | `a_later_conversion_keeps_*` |
| A change whose lesson is gone that day | Waits (`Missing`), between the lessons either side in the term | `a_converted_change_of_a_class_gone_since_waits_for_the_person`, `a_change_of_a_class_gone_before_converting_finds_its_neighbours` |
| A change of an added date taken out since | Goes with the date: a removed record | `a_quiz_on_an_added_date_taken_out_goes_with_the_date` |
| A stale copy converted first, then the old version's newer edit arrives | The newer edit holds | `a_stale_copy_converted_first_keeps_*` |
| One change placed over older meetings on one device, newer on another | The lesson over the newer meetings | `a_change_converted_over_older_meetings_follows_the_newer_ones` |
| A change taken back on one device, a meeting added on the other | Stays taken back | `a_meeting_added_after_a_removal_does_not_bring_the_change_back` |
| The meetings moved on one device, the change's room edited on the other | On the newer meetings' lesson, with the new room | `a_room_changed_after_the_meetings_moved_does_not_move_the_change` |
| A change of an added date the conversion already made a lesson of | On that lesson, found by the id the date gave it | `a_quiz_marked_on_an_added_date_after_it_was_converted_holds`, `a_quiz_written_again_on_a_converted_date_stays_a_quiz` |
| A change of a converted added lesson the person removed since | Goes with that lesson, never to another added that day | `a_quiz_on_a_removed_added_lesson_does_not_move_to_a_new_one` |
| A lesson the person chose, and one a later conversion works out | The person's choice | `a_lesson_kept_as_ones_own_holds_over_a_later_conversion` |
| Only the meetings changed on the old version, a copy converted first | Placed again over the newer meetings | `a_copy_converted_first_places_the_change_over_newer_meetings` |
| Several changes of one lesson | A record each, merged by when each was saved | `a_course_has_one_session_per_slot_in_one_state` |

**The conversion's states, enumerated.** The rows above are cases; these
tests run every combination of the states two devices can leave one old input
in, in every order of converting and merging, and require one timetable:

| What is enumerated | States | Test |
| --- | --- | --- |
| Two old-version edits of an old change (a cancellation with a room) | nothing, room, quiz, cancellation cleared, change deleted, first meeting moved earlier, a meeting added on another day, the meeting made longer, the meeting moved to another day | `every_pair_of_old_edits_to_a_change_converts_alike_in_any_order` |
| Two old-version edits of an added date with a quiz | nothing, cancelled, cancelled then quiz again, quiz deleted, date taken out, first meeting moved earlier | `every_pair_of_old_edits_to_an_added_date_converts_alike_in_any_order` |
| A new-version edit after converting, against an old-version edit unseen | exam, class, room; against nothing, room, quiz, cancellation cleared, deleted, a meeting added | `every_old_edit_against_a_later_new_edit_converts_alike_in_any_order` |

The orders: the merged old copies converted (the reference for old-version
edits), each converted then merged on a third device, and each device
converting first and then taking the other's copy. A new-version edit was made
on what its device showed, so for those the orders must agree with each other.

Beyond these, `any_history_converges_on_one_timetable` draws random histories
of three devices: edits on the old version, upgrades, edits on the new version
(marks, rooms, settling a waiting change), syncs in any direction the formats
allow, and reopening. It holds every history to what must be true of any of
them, so no second copy of the rules decides what each should show:

- once every device has upgraded and synced, all show one timetable, a new
  device reading the copy too;
- settling in another order of upgrades and syncs shows the same one, and so
  does letting every old copy reach every device before the rest upgrade
  (converting the merged old copies);
- a device that hands its copy over once and never comes back, never
  upgrading, leaves the others showing the same;
- with only old-version edits, the same history with no device upgrading
  until the end shows the same: upgrading along the way changes nothing;
- another round of syncs, and a reopen, change nothing;
- no record is left that the rules cannot read;
- the same next edit on two worlds that show the same leaves them alike.

A failing history shrinks to the shortest one that still fails. It runs 12
histories by default; `PROPTEST_CASES` runs more.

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
| Several records on one slot | A record each; each field holds the latest saved value, as synced records do |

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
person sees. A change whose meeting has no lesson that day any more becomes
a record of that lesson, gone, and waits for the person; one of an added date
the person took out since is dropped. Only a change nothing names for sure (a
meeting position past the course's meetings, or a slot another lesson holds)
stays as it is and is tried again.

Converting is no edit of the person's. Each old input (a change, an added
date) becomes one record of its own: what it says on its own, read over the
records of the inputs saved before it on that lesson; a read merges the
records of one lesson field by field, as it merges any. A record's id comes
from its old input alone, never from the timetable a device converts it with,
and each of its fields keeps the
time the person wrote it in its old row (the row's edit time where it kept
none), so every device and every copy that converts the same old change makes
the same record: an edit another device made to it since, or its removal,
stays the later. A field the person cleared in the old row keeps when they
cleared it, and an old change they deleted, or an added date they took out,
before converting becomes a removed record of the same id, so another device's
older copy does not bring it back; an old change of a date they took out goes
with the date. The old rows and dates the conversion retires are cleared at
the time just after their own last write, which any later edit outranks: a
device that converts a stale copy first still takes the old version's newer
edit when it arrives, and that time tells the conversion's removal from the
person's. The lesson a converted record names is where the course's meetings
place its old change, written at the conversion's time just after the
meetings' own, apart from every field: two devices placing one old change over
different meetings agree on the newer meetings' lesson. A lesson the person
chose outranks any the conversion worked out, whatever their times. Where the
meetings change after a change was converted and its lesson was never chosen,
the old change is placed again over them; and an old row the conversion
retired is read again where it carries an edit its record has not taken. Nothing written at the conversion's
time brings a removed record back. Each course is read
over its whole term, so a converted change knows the lessons either side of
it, as one made now does.

Example: two devices hold an old cancellation of Monday's class. On one, still
on the old version, the person takes it back and later updates; the other
updates after. The second device's cancellation converts to the record the
first already holds as removed, and the class runs on both.
