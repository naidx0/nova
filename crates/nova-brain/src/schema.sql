PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
-- What is deleted is overwritten, not only given free.
PRAGMA secure_delete = ON;
PRAGMA cache_size = -16000;
PRAGMA mmap_size = 268435456;

-- `place`: a folder. `cursor`: how far it was read. `away`: where it came from is not connected any more, so nobody sees it.
CREATE TABLE IF NOT EXISTS feeds (
    key TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, place TEXT NOT NULL DEFAULT '', agents INTEGER NOT NULL DEFAULT 0,
    cursor TEXT NOT NULL DEFAULT '', looked INTEGER NOT NULL DEFAULT 0, wrong TEXT NOT NULL DEFAULT '',
    asks INTEGER NOT NULL DEFAULT 0, away INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;

-- `worth`: it is worth the person's time. `said`: who says so, 0 the rules and they are not sure, 1 the rules, 2 a model, 3 the
-- person. `brief`: it matters for a day. `read`: up to when a model has seen it. `space`: the project of a talk with an agent. `machine`: nobody reads an answer to it.
-- `same`: this is that one, under another address. `wrote`: the person has written to them. `worth`: what the
-- person said of all that comes from them.
CREATE TABLE IF NOT EXISTS people (id INTEGER PRIMARY KEY, handle TEXT NOT NULL UNIQUE, name TEXT NOT NULL, same INTEGER, wrote INTEGER NOT NULL DEFAULT 0, worth INTEGER);
CREATE INDEX IF NOT EXISTS people_name ON people (name);
-- All addresses of one person. It is asked for each of whom something was cleared, and that can be thousands at once.
CREATE INDEX IF NOT EXISTS people_same ON people (coalesce(same, id));

CREATE TABLE IF NOT EXISTS talks (
    id INTEGER PRIMARY KEY, feed TEXT NOT NULL, ext TEXT NOT NULL, title TEXT NOT NULL, at INTEGER NOT NULL, many INTEGER NOT NULL DEFAULT 0,
    person INTEGER, line TEXT NOT NULL DEFAULT '', stand INTEGER NOT NULL, waits INTEGER NOT NULL DEFAULT 0, bulk INTEGER NOT NULL DEFAULT 0,
    machine INTEGER NOT NULL DEFAULT 0, until INTEGER, url TEXT, thing TEXT, space TEXT, topic TEXT NOT NULL DEFAULT '',
    worth INTEGER NOT NULL DEFAULT 1, said INTEGER NOT NULL DEFAULT 0, why TEXT NOT NULL DEFAULT '', brief INTEGER NOT NULL DEFAULT 0,
    read INTEGER NOT NULL DEFAULT 0,
    UNIQUE (feed, ext)
);
CREATE INDEX IF NOT EXISTS talks_stand ON talks (stand, at);
CREATE INDEX IF NOT EXISTS talks_waits ON talks (at) WHERE waits = 1;
CREATE INDEX IF NOT EXISTS talks_at ON talks (at);
CREATE INDEX IF NOT EXISTS talks_url ON talks (url) WHERE url IS NOT NULL;

CREATE TABLE IF NOT EXISTS entries (
    id INTEGER PRIMARY KEY, talk INTEGER NOT NULL, feed TEXT NOT NULL, ext TEXT NOT NULL, person INTEGER, mine INTEGER NOT NULL,
    at INTEGER NOT NULL, text TEXT NOT NULL, UNIQUE (feed, ext)
);
CREATE INDEX IF NOT EXISTS entries_talk ON entries (talk, at);
CREATE INDEX IF NOT EXISTS entries_at ON entries (at, feed);
CREATE INDEX IF NOT EXISTS entries_person ON entries (person, at);

-- The words of a message with who said it and what its talk is about, so that one question finds it by any of them. It keeps
-- no second copy of the text: `put` writes it.
CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5 (
    who, title, text, content = '', contentless_delete = 1, tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER IF NOT EXISTS entries_gone AFTER DELETE ON entries BEGIN DELETE FROM words WHERE rowid = old.id; END;

-- `told`: the person has seen it over the list.
CREATE TABLE IF NOT EXISTS facts (id INTEGER PRIMARY KEY, text TEXT NOT NULL, talk INTEGER NOT NULL, at INTEGER NOT NULL, by TEXT NOT NULL,
    told INTEGER NOT NULL DEFAULT 0, UNIQUE (talk, text));

-- The letters that the person writes, each a `Wrote` as JSON, until they are gone.
CREATE TABLE IF NOT EXISTS wrote (id TEXT PRIMARY KEY, at INTEGER NOT NULL, it TEXT NOT NULL) WITHOUT ROWID;

-- What a talk was before something was done with it, so that all that went together is taken back together. `set_stand` and
-- `set_topic`: what it became, one of them. `says`: that in words.
CREATE TABLE IF NOT EXISTS was (
    batch INTEGER NOT NULL, talk INTEGER NOT NULL, stand INTEGER NOT NULL, until INTEGER, topic TEXT NOT NULL, by TEXT NOT NULL, at INTEGER NOT NULL,
    set_stand INTEGER, set_topic TEXT, says TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (batch, talk)
) WITHOUT ROWID;

-- What each question about letters took. `spent`: a `Spent` as JSON.
CREATE TABLE IF NOT EXISTS took (at INTEGER NOT NULL, agent TEXT NOT NULL, model TEXT NOT NULL, spent TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS took_at ON took (at);

CREATE TABLE IF NOT EXISTS dreams (at INTEGER PRIMARY KEY, came INTEGER NOT NULL, waits INTEGER NOT NULL, sorted INTEGER NOT NULL);

-- What was learned of somebody from what the person did with their letters. `goes`: 1 they are important, 0 they are not, nothing
-- when that was taken back, and then `never` anything again. `says`: the person is told. `since`: only what was done after that counted.
CREATE TABLE IF NOT EXISTS habits (person INTEGER PRIMARY KEY, goes INTEGER, many INTEGER NOT NULL, why TEXT NOT NULL,
    says INTEGER NOT NULL, never INTEGER NOT NULL DEFAULT 0, since INTEGER NOT NULL, at INTEGER NOT NULL);
-- What the rules alone said of a talk where that which was learned said something else.
CREATE TABLE IF NOT EXISTS ruled (talk INTEGER PRIMARY KEY, worth INTEGER NOT NULL, said INTEGER NOT NULL, why TEXT NOT NULL);
-- Which talks an agent got from the person.
CREATE TABLE IF NOT EXISTS given (talk INTEGER PRIMARY KEY, at INTEGER NOT NULL);

-- What agents did and what was taken back, for the other computers of the person.
CREATE TABLE IF NOT EXISTS backs (n INTEGER PRIMARY KEY AUTOINCREMENT, batch INTEGER NOT NULL, at INTEGER NOT NULL);

-- What was asked with a key of its own, so that it is done once: the line broke, or its window ended, before the answer came.
CREATE TABLE IF NOT EXISTS once (key TEXT PRIMARY KEY, batch INTEGER NOT NULL, at INTEGER NOT NULL) WITHOUT ROWID;

-- Letters that the person cleared. Their mailbox hears that they are read, now or when it can be reached again.
-- state: 0 it is to be read there, 1 Nova marked it, 2 it is to be unread again, 3 after that it is to be read once more.
CREATE TABLE IF NOT EXISTS marks (feed TEXT NOT NULL, ext TEXT NOT NULL, batch INTEGER NOT NULL, at INTEGER NOT NULL, state INTEGER NOT NULL, PRIMARY KEY (feed, ext)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS marks_batch ON marks (batch);
