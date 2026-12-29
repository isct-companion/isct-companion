# Anonymous identity and course review services

Two Cloudflare Workers back the app's optional course reviews:

- `identity/`: checks a school Google sign-in once and blind-signs the
  identity's pen (RFC 9474). It keeps one row per school account and never
  sees the pen. An account that lost its pen, or deleted it, gets a new
  one once (see "Exceptions"). The app keeps the pen's
  secret on the device and in the person's own LMS private files; neither
  service ever holds it.
- `reviews/`: stores reviews under pens, publishes the daily tag file, serves
  that file and comments with a daily pass, runs the nightly import, the
  moderation page and the model that suggests tags. While the night moves
  what waited into the database, writes answer 503 and the person tries again.
  Deleting an identity closes its pen here, and that night cuts its public
  reviews loose from it. The identity service has no part in it: only the app
  knows which account a pen belongs to.

The two share no database and no identifier. Logs, traces and Logpush are off
in both `wrangler.jsonc` files; keep them off. A log line with a time would let
the two services' records be matched.

Nothing here is deployed by CI. Every step below is done by hand by a
maintainer with access to the Cloudflare account named in the config files.

## Before launch

1. Google Cloud: a project of its own for the identity, with a Desktop client
   and an iOS client (OAuth consent screen with the `openid email` scopes).
   Test with a real school account that the ID token carries
   `hd: m.isct.ac.jp`, `email_verified` and the nonce. Do not launch if this
   fails: enrolment would have to be redesigned.
2. Put the client IDs (and the Desktop client's secret) in
   `config/anonymous-identity.yaml` and the IDs in `identity/wrangler.jsonc`
   `GOOGLE_CLIENTS`.
3. Signing key, made offline and kept in an offline backup:

   ```bash
   openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out signing.pem
   openssl pkcs8 -topk8 -nocrypt -in signing.pem -outform DER | basenc --base64url -w0 | tr -d =
   openssl pkey -in signing.pem -pubout -outform DER | basenc --base64url -w0 | tr -d =
   ```

   The first output is the `SIGNING_KEY` secret. The second (SPKI,
   `rsaEncryption`) goes in `config/anonymous-identity.yaml`
   `signing-keys` and in `reviews/wrangler.jsonc` `CERTIFICATE_KEYS` under
   the same id as `SIGNING_KEY_ID`. A later key goes last in `signing-keys`,
   under a new id; keep the earlier ones there and in `CERTIFICATE_KEYS`, or
   the pens they certified stop working.
4. Resources and secrets:

   ```bash
   cd workers && npm ci
   npx wrangler d1 create isct-companion-identity   # id into identity/wrangler.jsonc
   npx wrangler d1 create isct-companion-reviews    # id into reviews/wrangler.jsonc
   npx wrangler d1 execute isct-companion-identity --remote --file identity/schema.sql
   npx wrangler d1 execute isct-companion-reviews --remote --file reviews/schema.sql
   npx wrangler r2 bucket create isct-companion-reviews
   npx wrangler secret put SIGNING_KEY -c identity/wrangler.jsonc
   npx wrangler secret put PERSON_KEY -c identity/wrangler.jsonc   # 32 random bytes, base64url
   npx wrangler secret put DATA_KEY -c reviews/wrangler.jsonc      # 32 random bytes, base64url
   ```

   `PERSON_KEY` and `DATA_KEY` also go in the offline backup: without
   `PERSON_KEY` no account can be told apart, and without `DATA_KEY` no
   review can be found or changed.
5. A Cloudflare Access application on `moderation.isctcomp.app` for the
   moderators; its issuer and audience go in `ACCESS_ISSUER` and
   `ACCESS_AUDIENCE`.
6. Deploy the identity Worker first (the review Worker binds to it):

   ```bash
   npx wrangler deploy -c identity/wrangler.jsonc
   npx wrangler deploy -c reviews/wrangler.jsonc
   ```

   Then measure how long one signature takes on the deployed Worker.
7. Try the tag model on real comments before launch; change the model
   (`AI_MODEL`) or the rules if more than 5% of tags are wrong. The same
   model points out, on the moderation page, author's tags that a waiting text
   contradicts; only a moderator takes a tag off.
8. Earlier years' counts, if there are any, as a JSON array of `PastClass`
   (`reviews/src/publication.ts`):

   ```bash
   npx wrangler r2 object put isct-companion-reviews/past.json --file past.json --remote
   ```

## Exceptions

An account that may not enrol any more shows its owner a code of 16 hexadecimal
digits. Once you have decided to let them enrol again, remove its row; check
that exactly one row matches first:

```bash
npx wrangler d1 execute isct-companion-identity --remote \
  --command "SELECT replaced FROM member WHERE hex(person) LIKE '<CODE>%'"
npx wrangler d1 execute isct-companion-identity --remote \
  --command "DELETE FROM member WHERE hex(person) LIKE '<CODE>%'"
```

An author who objects to a suspension copies a code from My reviews. Enter it
under "Lift a suspension" on the moderation page.

## Checks

```bash
cd workers && npm run check
```
