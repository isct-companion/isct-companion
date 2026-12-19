# Subscription fixtures

Prepare the public Isct-Data inputs for the tests in `app-rules`, `app-local`,
`app-jobs`, `app-school` and `app-core`.

```sh
node crates/app-core/tests/fixtures/fetch-isct-data.mjs
```

The script pins the source revisions and verifies the downloaded bytes. It
reuses verified local files. CI runs it before test compilation or execution.

The primary calendar fixture is the published v2 calendar. The earlier
`academic-calendar-v1.json` fixture exercises importing a v1 subscription.
The pinned admission guides include real group and recommendation marks used
by the persistence tests. `index.json` supplies the expected
content hashes for the subscription client's verification test.
