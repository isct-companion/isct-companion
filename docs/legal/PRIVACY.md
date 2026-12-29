# IsctCompanion privacy policy

Updated: 28 December 2026

IsctCompanion is an independent study companion for Institute of Science Tokyo.
It is developed by Gliese129 and OHNope and is not an official university app.
This policy describes the iPhone and iPad app, including its share extensions.

## Data on your device

The app stores your settings, study plans, school records, downloaded materials,
assignment files and diagnostic logs on your device. School sign-in details and
authentication secrets are stored in the operating system's Keychain. Eligible
Keychain items can synchronize through your iCloud Keychain settings.

If you use Matrix card scanning or import an authentication image, recognition
runs on your device. Camera and photo access are used for the features you
choose. Notifications use the device's notification system.

## School services

When you connect a university account, your device communicates directly with
university services to sign in and retrieve your school information. Files you
choose to send to an LMS assignment draft are transmitted to the university's
LMS. The university controls these accounts and services and applies its own
privacy policies.

The developers do not receive your school password through a developer
service or keep a server-side copy of your school records. The app has no
advertising or usage analytics SDK. The only services the developers operate are
the optional anonymous identity and course reviews described below.

## Optional anonymous identity and course reviews

Course reviews are optional. Nothing is sent to these services until you set up
an anonymous identity, or open Settings → Anonymous identity or the reviews
while the LMS already holds an identity you set up on another device: the app
then asks whether that one is still valid. Once a device has the identity, the
app contacts the services when you open or write reviews or manage the identity,
and, when it starts and about once a day in the background, to fetch the day's
reviews and check that the identity is still valid.

**Anonymous identity.** When you set it up, you sign in with your school Google
account in a separate Google sign-in used only for this. Google's answer goes to
the identity service, which checks that the account belongs to the school and
keeps one record per school account: a keyed hash of Google's account number,
whether it has replaced or deleted its identity, a public key that lets your
devices have the record closed, and a hash used to retry an interrupted enrolment. It does not store the
sign-in token, your email address or your name. The service signs your
identity without seeing it (a blind signature), so its records do not say which
identity belongs to which account.

The identity itself is a random secret on your device. When you set it up, the
app also writes it, over your own LMS connection, to one file in your private
files at the university's LMS (`IsctCompanion-anonymous-identity.json`). Your
other devices read it there. It does not pass through the developers' services.
The LMS lets only you open the file; the people who administer the LMS may be
able to, and whoever has it can use your identity and see its reviews. If every
device and the file are lost, the same account can take a new identity once, and
you can no longer change or delete the old one's reviews yourself. After that,
the app shows a code you can send to the developers. The code is part of the
keyed hash; it says nothing of your identity or your reviews.

**Course reviews.** Reviews, the tags you choose, an optional score from 0 to
100 and an optional comment are stored under your identity, not under your
account. Comments are public after a moderator reads them; tags and score bands
are published in a file every member downloads. Scores are used only for
anonymous aggregate statistics: how many people of a course and teacher fall in
each band. Individual scores are not published. Stored identities and scores are
encrypted, and review records are named by keyed hashes. A moderator can return
a comment and suspend writing for an identity. If you object to a suspension, the
app gives you a code that lets a moderator lift it without seeing your reviews. Reports you make about a comment
are stored with the comment.

To limit bulk copying, the service counts how many courses' comments each
identity reads per day; it does not store which courses. These counts are
deleted daily.

Comments are processed by Cloudflare Workers AI, on the same provider as the
services, to suggest tags and to show a moderator which of your own tags a
comment contradicts. Suggested tags are marked and you can remove them. A
moderator can remove a tag that does not fit your comment; My reviews shows
which, and you can change the review and send it again.

**What this means.** The developers do not know which identity belongs to which
student. Reviews and scores written under one identity are linked to each
other, so someone who reads several of them may still recognise the author,
for example from the courses or the writing style. If the services' data and
keys were both disclosed together, combining them with other records such as
class lists could identify a person.

**Hosting.** The two services run on Cloudflare as separate services with
separate databases and no identifier in common, with request logging turned
off. Only when you delete your identity does one pass something to the other:
the app sends the review service one request, and that service hands the identity
service the public key that closes your account's record. For that moment it
handles the key together with your identity; it neither stores nor logs the key.
Cloudflare processes connection information
such as IP addresses to deliver the services under its own privacy policy.

**Deleting.** You can delete each review in My reviews; it leaves the services
within three days. Settings → Anonymous identity → Delete identity ends the
identity for good:

- Your public reviews stay, anonymously. The next nightly update removes what
  ties them to your identity and to each other, so afterwards neither you nor
  the developers can tell which were yours. Delete those you do not want to stay
  first.
- Reviews with a change or a deletion that has not taken effect are deleted
  whole, and what was waiting is not published.
- The file in the LMS and the identity on this device are deleted. If the LMS
  cannot be reached, the app says so and you can delete the file there. Your
  other devices can no longer write with the identity; they drop it the next
  time they check it, and until then can still show the reviews they have, and
  read others that day.
- The identity service keeps your account's record, marked as closed, and the
  review service keeps the closed identity's public key and certificate. They
  are kept without a time limit and used only so that a deleted identity cannot
  be used again and an account cannot take another one. If you deleted it by
  mistake, the app shows a code you can send to the developers, who can then
  remove the record.

The hosting provider keeps a history of the databases for up to 30 days, so
what is deleted or separated leaves that history later.

## Optional cloud synchronization

You can enable iCloud, Google Drive or both to keep copies of workspace data in
your own cloud account and synchronize your devices. Google Drive authorization
requests access to this app's private application-data folder (`drive.appdata`),
not general access to all files in your Drive. The app uses that access to read,
write and manage its backups. It does not use Google account data for advertising,
sell it, or transfer it to a developer-operated server.

Apple and Google process the cloud data and connection information needed to
provide their services under their own privacy policies. Cloud synchronization
is optional. Turning it off does not itself delete existing cloud copies.

## Other network requests and sharing

The app downloads public reference data, such as academic calendars, from the
project's GitHub data repository. Network services, including GitHub and the
university, can receive connection information such as your IP address when your
device contacts them. Links and school web pages you open may connect to other
services under those services' privacy policies.

Backup files and application logs are shared only when you choose an export or
sharing action. Review files before sharing them. Contacting the developers
through GitHub also sends the information you choose to include to GitHub; public
issues are visible to others.

Send feedback in Settings opens a Google Form in your browser, with the app
version and your device's system version filled in. The form asks you to sign in
to Google and records your email address with your response, so the developers
can reply and unsigned spam cannot reach them. Screenshots you attach are stored
in the maintainer's Google Drive. Google processes what you submit under its own
privacy policy; the app itself sends nothing.

## Your controls and deletion

Settings lets you remove saved school sign-in details, disconnect cloud
synchronization, delete the anonymous identity, clear school caches or reset
this device. Resetting this device removes its anonymous identity and keeps the
file in the LMS, which brings it back once you connect the LMS. The reset screen
lists what the selected action deletes and keeps. Exported files, course notes,
diagnostic logs, cloud copies and copies on other devices may remain depending
on the action; manage those copies separately in Files, the cloud provider or
the relevant device. System backups and iCloud Keychain are managed in your
Apple account and device settings.

## Contact and changes

Privacy questions can be raised at
[the project issue tracker](https://github.com/isct-companion/isct-companion/issues).
Do not post passwords, authentication tokens or private school records.
Changes to this policy will appear here with an updated date.
