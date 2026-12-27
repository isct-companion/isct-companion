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
| Merged courses and the memberships their quarters imply                                         | Derived cache         | SQLite school-cache tables (`merged_rows`)                      | May be rebuilt                                                  |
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
in `scheduleOverrides`. Ownership is by table: backup and cloud sync
read the user tables only. Because a damaged file would take the user tables
with the caches, daily maintenance keeps the copy above, in the format Settings
imports.

## Merging personal records

Cloud copies, imports and restores merge record by record, and field by field
within a record (`approach/cloud-record-merge`). `data/edit_history.rs` keeps in
each record's `history` when every field was last written, and a merge takes the
later write of each:

- Changes of different fields all stay. Fields that only mean something together
  (a start and an end time) count as one; `lessonLog`, `extraClasses` and `terms`
  merge item by item. Nobody is asked: of two changes of one field, the later is
  kept. The other is gone, and one made offline never reached the cloud's
  earlier versions either.
- A cleared field and a removed item keep their time, so an older copy does not
  bring them back. A deleted record stays deleted unless it was edited later.
- The time is a hybrid logical clock: this device's clock, but past every time
  the record already carries. An edit that knew of another is always the later.
- The defaults every device starts with are older than any edit.
- A record an earlier version wrote carries no history, or one whose `rev` is
  behind the record's. All of it counts as written at its edit time. The document
  format is unchanged, so earlier versions keep syncing and compare whole records.

Taking a maximum gives the same record in any order of merges, over any clouds;
the tests check every grouping of random copies.

Every writer of a synced table records its edit (`edit_history::record`); a
setting keeps its history in the settings row `history:<key>`, which never
leaves the device by itself. Views read rows without it.

## Reset

Settings offers two resets. Core's reset service decides what to remove and
`app-local` applies the store changes. Both affect only this device and write
no tombstones.

- **Clear school caches and resync** deletes the school, reference and derived
  caches (every school-cache table, `offerings`, `offerings_fts`),
  `dataset_state`, `sync_runs`,
  the cache settings rows (`kyomuAcademicIdentity`, `kyomuSearchOptions:*`)
  and the LMS token. Options
  also remove the school WebView cookies and downloaded attachments. User
  tables, overlays, subscriptions (kind, URL, on/off), scheduled tasks, settings,
  saved credentials, notes and `course_identity_map` (the course ids overlays and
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

- `IsctCompanion.json` is the readable versioned workspace export in the
  provider's private app folder.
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
