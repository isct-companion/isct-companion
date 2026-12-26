-- One row per school account that enrolled. No token, address, name, `sub`,
-- IP address or time of day is stored.
CREATE TABLE member (
  person       BLOB PRIMARY KEY,           -- HMAC-SHA256(PERSON_KEY, sub)
  blinded_hash BLOB NOT NULL,              -- SHA-256 of the blinded pen last signed, for a lost answer
  key_id       INTEGER NOT NULL,           -- the signing key that signed it
  manage_key   BLOB NOT NULL UNIQUE,       -- Ed25519 public key that may delete this row
  month        TEXT NOT NULL,              -- YYYY-MM of the last claim
  replaced     INTEGER NOT NULL DEFAULT 0, -- 1 when that claim replaced a lost pen
  pending      BLOB,                       -- a replacement waiting for its signature
  pending_from TEXT,                       -- the day (YYYY-MM-DD, Japan) it may be signed
  leaving_from TEXT                        -- the day the row goes, once its owner asked for deletion
) WITHOUT ROWID;

-- How many pens each signing key has certified. It only grows, so the
-- reviews service can tell a forged pen from a deleted member.
CREATE TABLE issued (
  key_id INTEGER PRIMARY KEY,
  count  INTEGER NOT NULL
) WITHOUT ROWID;
