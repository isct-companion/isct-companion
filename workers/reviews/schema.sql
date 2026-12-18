-- Written at night only, every row of `pen` each time (src/nightly.ts): D1
-- keeps a history of writes that cannot be switched off.
CREATE TABLE review (
  key        BLOB PRIMARY KEY,     -- HMAC("review", pen, subject)
  id         TEXT NOT NULL UNIQUE, -- random, public
  subject    TEXT NOT NULL,
  state      TEXT NOT NULL CHECK (state IN ('public', 'hidden', 'deleted')), -- hidden: the text is held back
  month      TEXT NOT NULL,        -- first published, YYYY-MM
  tags       TEXT NOT NULL,        -- JSON: what the author chose
  ai_tags    TEXT,                 -- JSON: what the model added; NULL until processed
  ai_dropped TEXT NOT NULL,        -- JSON: added tags the author took back
  year       INTEGER,
  teachers   TEXT,                 -- JSON: Japanese names
  lang       TEXT,
  body       TEXT,
  body_tr    TEXT,                 -- JSON: machine translations by language; NULL until processed
  score      BLOB,                 -- encrypted 0-100; no answer ever carries it
  pen_enc    BLOB NOT NULL         -- encrypted pen, read only to suspend it
) WITHOUT ROWID;
CREATE INDEX review_subject ON review (subject);

CREATE TABLE pen (
  key  BLOB PRIMARY KEY,           -- HMAC("pen", pen)
  data BLOB NOT NULL               -- encrypted record padded to a fixed size (src/pens.ts)
) WITHOUT ROWID;
