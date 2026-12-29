-- Written at night only, every row of `pen` each time (src/nightly.ts): D1
-- keeps a history of writes that cannot be switched off.
CREATE TABLE review (
  key        BLOB PRIMARY KEY,     -- HMAC("review", pen, subject); random once the pen was closed
  id         TEXT NOT NULL UNIQUE, -- random, public; another one with each new text
  subject    TEXT NOT NULL,
  state      TEXT NOT NULL CHECK (state IN ('public', 'hidden')), -- hidden: the text is held back
  tags       TEXT NOT NULL,        -- JSON: what the author chose
  ai_tags    TEXT,                 -- JSON: what the model added; NULL until processed
  ai_dropped TEXT NOT NULL,        -- JSON: added tags the author took back
  removed    TEXT NOT NULL,        -- JSON: tags a moderator took off, which do not fit the text
  year       INTEGER,
  teachers   TEXT,                 -- JSON: Japanese names
  lang       TEXT,
  body       TEXT,
  score      BLOB,                 -- encrypted 0-100; no answer ever carries it
  pen_enc    BLOB                  -- encrypted pen, read only to suspend it; NULL once it was closed
) WITHOUT ROWID;
CREATE INDEX review_subject ON review (subject);

CREATE TABLE pen (
  key  BLOB PRIMARY KEY,           -- HMAC("pen", pen)
  data BLOB NOT NULL               -- encrypted record padded to a fixed size (src/pens.ts)
) WITHOUT ROWID;
