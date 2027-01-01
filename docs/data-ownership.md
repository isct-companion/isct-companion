# Data ownership and local storage

This document is the authority for persistence boundaries. Cloud transport and
merge behavior are deliberately out of scope.

| Data                                                                                            | Owner                 | Storage                                                         | Deletion / lifetime                                             |
| ----------------------------------------------------------------------------------------------- | --------------------- | --------------------------------------------------------------- | --------------------------------------------------------------- |
| LMS courses, assignments and material metadata                                                  | School                | SQLite school-cache tables                                      | `lastSeenAt` / `missingSince`; never a user tombstone           |
| Kyomu registrations, grades, GPA and requirements                                               | School                | SQLite school-cache tables                                      | `lastSeenAt` / `missingSince`; refreshed from the school site   |
| Syllabus offerings and detail content                                                           | Official source       | SQLite reference cache                                          | Refresh TTL; may be rebuilt                                     |
| Academic calendar, departments and recommendations                                              | Official subscription | SQLite reference cache                                          | `lastSeenAt` / `missingSince`; may be rebuilt                   |
| Room table: what the school's rooms are called, for every room shown or looked up               | Official subscription | SQLite reference cache (`room_table`)                           | Replaced when the published file changes; may be rebuilt        |
| Structured syllabi: the files of the courses opened on this device                               | Official source       | SQLite reference cache (`syllabus_files`)                       | Replaced when the published file changes; may be rebuilt        |
| Assignment marks and course overrides                                                           | User                  | Dedicated SQLite overlay tables                                 | Explicit soft delete only; overlays survive missing school rows |
| Events, plans, plan items and manual courses                                                    | User                  | SQLite user tables                                              | Explicit soft delete only                                       |
| Changes to single class sessions and added class dates, one record per change                   | User                  | SQLite user table (`session_records`)                           | Explicit soft delete only; an undo deletes its own records      |
| Markdown course notes                                                                           | Local user            | Course notes directory, in no backup or cloud copy              | Never removed by cache cleanup                                  |
| Downloaded school attachments and thumbnails                                                    | Cache                 | Course materials directory / memory                             | May be evicted by cache policy                                  |
| Merged courses and the memberships their quarters imply                                         | Derived cache         | SQLite school-cache tables (`merged_*`)                         | May be rebuilt                                                  |
| Room changes of the person's courses, for the reminder plan                                     | Derived cache         | SQLite school-cache tables (`room_changes`)                     | Told for two days; an earlier change cannot be rebuilt          |
| Search indexes and parsed projections                                                           | Derived cache         | SQLite FTS / memory                                             | May be rebuilt                                                  |
| Appearance, locale, school content language, active view, download path and refresh preferences | Device                | Device settings                                                 | Local to one device                                             |
| Import runs, refresh timestamps, logs and connection state                                      | Runtime               | SQLite runtime tables                                           | Local diagnostic/refresh state                                  |
| School credentials and OTP material                                                             | Secret                | OS credential vault; optional AES-256-GCM cloud file            | Cloud sync is opt-in and never uploads plaintext                |
| OAuth tokens                                                                                    | Secret                | OS credential vault                                             | Device-local; never exported or returned to the WebView         |
| Cloud credential-encryption password                                                            | Secret                | OS credential vault                                             | Device-local; shown or copied only after the device check       |
| School WebView cookies and restore location                                                     | Session/device        | WebView store / app data                                        | Session or explicit restore preference                          |
| Latest copy of the user tables                                                                  | Local user            | `local/user-snapshot/workspace-latest.json`                     | Replaced by daily maintenance                                   |

All SQLite tables above share one file, `store/<generation>/store.db`, so a
commit is whole across all of them. A store of an older, known user format is
upgraded in place when it opens; one of a format this build does not know is
refused untouched. User format 4 added `session_records`: class-session changes
of the older format (`scheduleOverrides` rows of a class, and a course's
`extraClasses`) are converted into it as ordinary edits after the store opens
and after a copy is merged or restored. Corrections of the exam timetable stay
in `scheduleOverrides`. User format 5 added `user_document`.

## Upgrade and version boundaries

The store upgrades user formats 3 through 10 to 11 and school formats
through 19/20 to 21/22 for the same build. The schema copies and the version
stamp commit together. A failed copy leaves the previous tables available for
a retry. Changes to a device's SQLite layout require no change to a peer's
store. Two clients never open the same database.

- `synced_settings` holds the settings generated from Automerge. The wire key
  stays `settings`. Device identity, device preferences and local state live in
  `local_settings`. School identity belongs to `school_identity` and a cache
  reset clears it. Neither device nor school settings enter the user document.
- Course credit components are numeric columns. A department's recommendations
  live once in `recommended_courses`, in guide order. Catalog search uses the
  offering's stable local integer key. No replicated id depends on that key.
- JSON backups have their own schema version. The importer reads versions 6
  through 12. Version 12 requires an `unread` array for records, tables and
  settings the exporting version cannot read. Older importers reject the file
  instead of treating those records as missing. Restore honours deletions and
  explicit clears, preserves unknown fields an older copy lacks, and stops if
  the academic setup cannot be read.

Only the user document syncs. Local tasks and course identity mappings stay on
the device. Daily maintenance keeps a JSON backup of the user's synced records
and preferences in case the database file is damaged.

## The user document

The person's records and synced settings live in one Automerge document
(`approach/cloud-record-merge`; the table `user_document`, one row). The SQLite
user tables and the synced settings rows are generated from it
(`app-local`'s `store/user_document.rs`): a write goes into the document first,
and nothing else writes them. Cloud copies, imports, restores and other
devices' edits all reach the store as a document that is merged into this one.

Before the Rust rewrite, all devices must run the same version. Upgrade them
all before resuming sync. From the rewrite onward we recommend keeping versions
aligned. Different releases can sync while they share Automerge format 11.
An older client may hide records it cannot read. They stay in Automerge and
keep their local revision in `user_hidden_revisions` until they return.
A peer with an incompatible format stops the sync before any write.

For a column on a user table generated from Automerge, update the Rust struct,
its `record!` mapping and `COLUMN_SCHEMA`, then bump `USER_SCHEMA_VERSION`.
The upgrade regenerates changed tables from the document and carries revisions
forward. Give new fields a default or use `Option`. Keep the serialized name
when renaming a Rust field. Retiring a field leaves its key in the document
for other devices. Changing a key's meaning or how fields merge requires a
separate compatibility review and may require a new document format.

- Each field is one key, `<table>/<record id>/<field>` (`merge/document.rs`,
  `merge/units.rs`). Changes of different fields all stay. Fields that only mean
  something together (a start and an end time) are one key; `lessonLog`,
  `extraClasses` and `terms` have one key per item.
- What an edit is about names its record, so two devices that first edit the
  same exam, course or assignment, or mark the same day without classes, write
  the same record. Records one device
  makes, such as an event, keep the id it gave them. Courses go by their
  external keys; each device's own ids stay on it.
- Of two edits of one field, one that had seen the other wins, whatever the
  clocks say; of two that had not, the one recorded later. `document::read` is
  the only place that decides this. Automerge keeps the value that lost, and
  `read` returns it after the one that shows.
- A cleared field is `null` and a deleted record has a `deletedAt` field, both
  compared by time like any edit. A deleted record stays deleted unless it was
  edited later.
- The defaults every device starts with are older than any edit.

Copies made before the document (`merge/old_copy.rs`: the user tables of older
stores, `IsctCompanion.json`, backup files) are converted into a document of
their own, each field at the time it was last edited, and then merged. They are
never written into a document that has synced. Converting one copy anywhere,
any number of times, gives the same changes.

A backup file stays readable JSON of the user tables, with each record's edit
times in `history`. Restoring one from before class-session records existed
converts its session changes as part of the restore, as edits made now.

## Reset

Settings offers two resets. Core's reset service decides what to remove and
`app-local` applies the store changes. Both affect only this device and write
no tombstones.

- **Clear school caches and resync** deletes the school, reference and derived
  caches (every school-cache table, `offerings`, `offerings_fts`),
  `dataset_state`, `sync_runs`,
  the `school_identity` table
  and the LMS token. Options
  also remove the school WebView cookies and downloaded attachments. User
  tables, overlays, subscriptions (kind, URL, on/off), scheduled tasks, settings,
  saved credentials, notes and `course_keys` (the course ids overlays and
  plans point at) stay.
- **Full reset** deletes every table and settings row, the saved school
  credentials and the WebView cookies, then writes first-launch defaults with a
  new device id. Cloud sync is disconnected first; no local copy is kept, so
  the data comes back only from a cloud copy or an exported backup file.
  The course folder (notes and downloads), cloud copies, cloud authorization
  and logs stay.

## Stable source keys

School entities are addressed by an opaque `sourceKey` generated by the Rust
backend. The frontend must never construct one.

```
lms:{accountScope}:course:{lmsCourseId}
lms:{accountScope}:assignment:{cmid}
lms:{accountScope}:material:{cmid}
kyomu:{accountScope}:{recordKind}:{externalId}
syllabus:{academicYear}:offering:{offeringCode}
reference:{dataset}:{version}:{recordId}
```

`accountScope` is `default`: only the device owner signs in, so it never
names a username or credential. User-created records use backend-generated UUIDv7 IDs.

Overlays reference `sourceKey`, not a device-local database ID. A missing
school row hides its overlay from composed UI views but does not delete it.

## Time policies

- A refresh TTL controls when a source should be fetched again.
- An eviction TTL controls when disposable bytes may be removed.
- Session and credential expiry are lifetime policies, not refresh TTLs.
- User data has no eviction TTL.

The backend contract is the single source of policy values.

## Cloud files

Rust owns cloud authorization, provider requests, conflict detection, export
and restore. The WebView can start an operation and display its result, but it
cannot read tokens, workspace export bytes, school credentials or encryption
keys. The one exception is a secret the person asks to see in Settings: Core
hands it over once the system confirmed the device's owner (`saved_secrets`).

- `IsctCompanion.automerge` is the user document, in the provider's private app
  folder. Its own history gives the restore list.
- `IsctCompanion.json` is the copy versions before the document wrote. It is
  read once, when the provider holds no document yet, and never deleted. Its
  format number is then raised and the rest of it left as it was, so older
  versions stop and ask for an update. A cloud that never had this file gets one
  without records, for the same reason.
- `IsctCompanion.credentials.json` is optional and contains only an authenticated
  encrypted school-credential bundle.
- A new credential encryption password is 12–128 characters (Core's
  `cloud_credentials::PASSWORD_LENGTH`; a passphrase fits) and stays in a
  separate device-local credential-vault entry, saved only after the backup it
  opened or wrote succeeded. Another device must be given the same password
  explicitly.
- Any device changes that password once the current one has opened the file, and
  any device deletes the file without one. Credential sync counts as on only
  where the device's password opens the file Drive holds now
  (`CredentialBackupState`). Logins saved on devices stay.
