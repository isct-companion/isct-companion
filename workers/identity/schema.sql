-- One row per school account that enrolled, for good: it is what keeps an
-- account to one identity. No token, address, name, `sub`, IP address or date
-- is stored.
CREATE TABLE member (
  person       BLOB PRIMARY KEY,           -- HMAC-SHA256(PERSON_KEY, sub)
  blinded_hash BLOB NOT NULL,              -- SHA-256 of the blinded pen last signed, for a lost answer
  key_id       INTEGER NOT NULL,           -- the signing key that signed it
  replaced     INTEGER NOT NULL DEFAULT 0  -- 1 once the account replaced a lost or deleted pen
) WITHOUT ROWID;

-- How many pens each signing key has certified. It only grows, so the
-- reviews service can tell a forged pen from a deleted member.
CREATE TABLE issued (
  key_id INTEGER PRIMARY KEY,
  count  INTEGER NOT NULL
) WITHOUT ROWID;
