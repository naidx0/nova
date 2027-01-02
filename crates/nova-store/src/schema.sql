-- Runs at every start, so a file from before gets what is new. What is there already never changes its shape here.

-- One counter for every write, and who this host is for life.
CREATE TABLE IF NOT EXISTS host (id BLOB NOT NULL, rev INTEGER NOT NULL);

-- Every start of a host on this file, and the last `rev` it gave; nothing while it runs. What a window has from a start
-- that is not here, or from after its last `rev`, is not from this file's past.
CREATE TABLE IF NOT EXISTS starts (id BLOB PRIMARY KEY, last INTEGER) WITHOUT ROWID;

-- Workspaces, things and decisions: everything a window watches, by `rev`. Something deleted stays as a `gone` row, so
-- a window that was away hears of it. It gets a new key then: what lies at the old one belongs to nobody any more.
CREATE TABLE IF NOT EXISTS rows (key INTEGER PRIMARY KEY, id BLOB NOT NULL UNIQUE, rev INTEGER NOT NULL, json TEXT NOT NULL);
-- Each step of an agent wrote a page of an index by `rev`. Which rows changed since this start is in memory (`Lately`), and who
-- was away for longer is told after a look at all rows. An engine from before makes the index again when it gets this file.
DROP INDEX IF EXISTS rows_rev;

-- `key` is the thing's own key times 2^32 plus the item's place, so a thread lies together, in order.
-- `open` is 1 while something is still to come: a message that waits, words that stream, a call, a question.
CREATE TABLE IF NOT EXISTS items (
    key INTEGER PRIMARY KEY, id BLOB NOT NULL UNIQUE, rev INTEGER NOT NULL, open INTEGER NOT NULL, json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS items_rev ON items (key >> 32, rev);
CREATE INDEX IF NOT EXISTS items_open ON items (key) WHERE open = 1;

-- The ends of turns that say what they used, by when they were. The file sees to it, so an older engine cannot leave one out.
-- `ends_left` has a row while those from before this table are not in it: an index would hold up the first start.
-- A trigger takes the conflict rule of whoever wrote, so none stands in it.
CREATE TABLE IF NOT EXISTS ends (item INTEGER PRIMARY KEY, at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS ends_at ON ends (at);
CREATE TABLE IF NOT EXISTS ends_left (id INTEGER PRIMARY KEY);
CREATE TRIGGER IF NOT EXISTS ends_new AFTER INSERT ON items WHEN new.open = 0 AND instr(new.json, '"spent":{') > 0
    BEGIN INSERT INTO ends SELECT new.key, json_extract(new.json, '$.at')
        WHERE NOT EXISTS (SELECT 1 FROM ends WHERE item = new.key); END;
CREATE TRIGGER IF NOT EXISTS ends_changed AFTER UPDATE ON items WHEN new.open = 0 AND instr(new.json, '"spent":{') > 0
    BEGIN INSERT INTO ends SELECT new.key, json_extract(new.json, '$.at')
        WHERE NOT EXISTS (SELECT 1 FROM ends WHERE item = new.key); END;

-- Only the first start without message_revs knows where the old writer stopped. A new file has no host yet.
CREATE TABLE IF NOT EXISTS legacy_messages (id INTEGER PRIMARY KEY, last INTEGER NOT NULL);

-- No row until the first rewrite. NULL means the original send was already lost before upgrade.
-- Files with the old NOT NULL constraint have no legacy boundary and keep their existing behaviour.
CREATE TABLE IF NOT EXISTS message_revs (item INTEGER PRIMARY KEY, first_rev INTEGER);

-- Direct messages to people have neither a run nor a pick, even after a shared thread loses its guests.
CREATE TEMP VIEW IF NOT EXISTS message_sends AS
    SELECT key, rev, json, CASE
        WHEN item IS NOT NULL THEN first_rev
        WHEN rev > coalesce((SELECT last FROM legacy_messages), 0) THEN rev
        WHEN json_extract(json, '$.run') IS NULL
             AND (json_extract(json, '$.body.said.sent') = 'waiting'
                  OR (json_extract(json, '$.body.said.sent') = 'taken'
                      AND json_extract(json, '$.body.said.by') = 'me'
                      AND json_extract(json, '$.body.said.pick') IS NULL))
        THEN rev END AS sent_rev
    FROM items LEFT JOIN message_revs ON item = key;

-- What was asked to be done, and what came of it. `hash` tells a repeat from another act with the same id.
CREATE TABLE IF NOT EXISTS acts (id BLOB PRIMARY KEY, hash BLOB NOT NULL, outcome TEXT NOT NULL, at INTEGER NOT NULL) WITHOUT ROWID;

-- The turn that runs in a thread, if one does. What is here when a host starts was cut off.
CREATE TABLE IF NOT EXISTS turns (thing BLOB PRIMARY KEY, run BLOB NOT NULL, agent TEXT NOT NULL, at INTEGER NOT NULL) WITHOUT ROWID;

-- Threads whose agent left something running. It ends with the agent's program, also when the host is killed, and then
-- the thread has to say so.
CREATE TABLE IF NOT EXISTS leftovers (thing BLOB PRIMARY KEY) WITHOUT ROWID;

-- Things that a person gave a name. Nova does not change it any more.
CREATE TABLE IF NOT EXISTS renamed (thing BLOB PRIMARY KEY) WITHOUT ROWID;

-- How each agent finds its own talk about a thread again, and the last place in the thread it knows of.
CREATE TABLE IF NOT EXISTS talks (
    thing BLOB NOT NULL, agent TEXT NOT NULL, resume TEXT, n INTEGER NOT NULL, PRIMARY KEY (thing, agent)
) WITHOUT ROWID;

-- Every name that a talk ever had with its agent: the agents' own logs keep them all, and what they say of these is
-- Nova's. A name stays when its thread is deleted. `named` has the moment from which none is missing.
CREATE TABLE IF NOT EXISTS sessions (name TEXT PRIMARY KEY, thing BLOB NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS named (since INTEGER NOT NULL);
-- The file sees to it, so an older engine cannot leave one out. A talk is always written as a new row.
CREATE TRIGGER IF NOT EXISTS talks_named AFTER INSERT ON talks WHEN new.resume IS NOT NULL
    BEGIN INSERT INTO sessions SELECT new.resume, new.thing
        WHERE NOT EXISTS (SELECT 1 FROM sessions WHERE name = new.resume); END;

-- Old keys of deleted things whose items are still to be cleared away, and up to which item before the index has its
-- turn. Key 0 is there while the index still holds words of what is gone.
CREATE TABLE IF NOT EXISTS clearing (key INTEGER PRIMARY KEY, until INTEGER NOT NULL);

-- Names (at the key of the item with place 0), messages and answers. Holds the index only, not the words.
CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5 (text, content = '', contentless_delete = 1, tokenize = 'unicode61 remove_diacritics 2');
-- What messages and answers say that is not in `words` yet: see `Store::indexes`.
CREATE TABLE IF NOT EXISTS words_wait (key INTEGER PRIMARY KEY, text TEXT NOT NULL);
-- For earlier versions, which do not know of that. Each of them notes its start so, and after a kill its search finds this all the same.
CREATE TRIGGER IF NOT EXISTS words_wait_over AFTER INSERT ON starts WHEN new.last IS NULL BEGIN
    INSERT OR REPLACE INTO words (rowid, text) SELECT key, text FROM words_wait;
    DELETE FROM words_wait;
END;

-- What a thread waits for: the end of what another thread (`upon`) does about message `id`, or the person's answer to
-- question `id`. `held`: a call of its agent is still there to take it. `answer` is there once it is known; a row goes in
-- the same write that hands the answer over, so nobody gets it twice.
CREATE TABLE IF NOT EXISTS waits (id BLOB PRIMARY KEY, thing BLOB NOT NULL, upon BLOB, held INTEGER NOT NULL, answer TEXT) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS waits_thing ON waits (thing);
CREATE INDEX IF NOT EXISTS waits_upon ON waits (upon);
CREATE INDEX IF NOT EXISTS waits_pending ON waits (thing) WHERE upon IS NOT NULL AND held = 0 AND answer IS NULL;

-- How a thread came about and how far it is from a person: who started it, how many starts deep, and how many messages
-- between agents lie between the last word of a person and what it does now.
CREATE TABLE IF NOT EXISTS chains (thing BLOB PRIMARY KEY, by BLOB, depth INTEGER NOT NULL, hops INTEGER NOT NULL) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS chains_by ON chains (by);

CREATE INDEX IF NOT EXISTS rows_server ON rows (rev) WHERE json >= '{"server"' AND json < '{"server#';
CREATE INDEX IF NOT EXISTS rows_rule ON rows (rev) WHERE json >= '{"rule"' AND json < '{"rule#';
CREATE INDEX IF NOT EXISTS rows_workspace ON rows (key) WHERE json >= '{"workspace"' AND json < '{"workspace#';
CREATE INDEX IF NOT EXISTS rows_decision ON rows (rev) WHERE json >= '{"decision"' AND json < '{"decision#';
CREATE INDEX IF NOT EXISTS rows_memory ON rows (rev) WHERE json >= '{"memory"' AND json < '{"memory#';
CREATE INDEX IF NOT EXISTS rows_errand ON rows (rev) WHERE json >= '{"errand"' AND json < '{"errand#';
CREATE INDEX IF NOT EXISTS rows_routine ON rows (rev) WHERE json >= '{"routine"' AND json < '{"routine#';
CREATE INDEX IF NOT EXISTS rows_batch ON rows (rev) WHERE json >= '{"batch"' AND json < '{"batch#';
CREATE INDEX IF NOT EXISTS rows_draft ON rows (rev) WHERE json >= '{"draft"' AND json < '{"draft#';
CREATE INDEX IF NOT EXISTS rows_plan ON rows (rev) WHERE json >= '{"plan"' AND json < '{"plan#';
-- SQLite uses these only for a question that says the same words.
CREATE INDEX IF NOT EXISTS rows_from ON rows (json_extract(json, '$.thing.from'))
    WHERE json >= '{"thing"' AND json < '{"thing#' AND json_extract(json, '$.thing.from') IS NOT NULL;
CREATE INDEX IF NOT EXISTS rows_copy ON rows (key)
    WHERE json >= '{"thing"' AND json < '{"thing#' AND json_extract(json, '$.thing.copy') IS NOT NULL;
CREATE INDEX IF NOT EXISTS rows_called ON rows (json_extract(json, '$.thing.name'), id)
    WHERE json >= '{"thing"' AND json < '{"thing#' AND json_extract(json, '$.thing.kind.thread') IS NOT NULL;

-- What agents made for the person, each thing once. `place`: the address of a file, or the talk and name of what was only
-- shown. `mark` tells what is in it. `gone`: nothing lies there now.
CREATE TABLE IF NOT EXISTS library (
    key INTEGER PRIMARY KEY, id BLOB NOT NULL UNIQUE, place TEXT NOT NULL UNIQUE, mark TEXT NOT NULL, at INTEGER NOT NULL,
    gone INTEGER NOT NULL, changed INTEGER NOT NULL, json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS library_changed ON library (changed);
CREATE INDEX IF NOT EXISTS library_at ON library (gone, at);
CREATE INDEX IF NOT EXISTS library_mark ON library (mark);
CREATE VIRTUAL TABLE IF NOT EXISTS made USING fts5 (text, content = '', contentless_delete = 1, tokenize = 'unicode61 remove_diacritics 2');
-- The words in such a file, for the person who looks for it. Of one that has none there is a row all the same.
CREATE VIRTUAL TABLE IF NOT EXISTS made_in USING fts5 (text, content = '', contentless_delete = 1, detail = none, tokenize = 'unicode61 remove_diacritics 2');

-- How often sessions were given a remembered sentence, by the day of the person counted from 1970 and by agent. Under day 0
-- stands the sum of what is older than `GIVEN` days.
CREATE TABLE IF NOT EXISTS given (memory BLOB NOT NULL, day INTEGER NOT NULL, agent TEXT NOT NULL, times INTEGER NOT NULL, PRIMARY KEY (memory, day, agent)) WITHOUT ROWID;

-- When something came into what is remembered, or changed there. `by`: a `MomentBy` as JSON.
CREATE TABLE IF NOT EXISTS moments (id BLOB PRIMARY KEY, at INTEGER NOT NULL, by TEXT NOT NULL, folder TEXT) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS moments_at ON moments (folder, at);
-- What it did, one by one. `n` is never given twice. `json`: a `MomentChange`. `ids`: the other sentences whose words are in it. `was`: those that
-- were otherwise before that or went, whole, and `after`: the sentence right after it, both for taking it back. `back`: when it was.
CREATE TABLE IF NOT EXISTS moment_lines (moment BLOB NOT NULL, n INTEGER NOT NULL, memory BLOB NOT NULL, json TEXT NOT NULL, ids TEXT NOT NULL, was TEXT, after TEXT, back INTEGER, PRIMARY KEY (moment, n)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS moment_lines_memory ON moment_lines (memory);

-- What only the host knows, by kind: what lies behind a decision, and what is still to be done about it.
CREATE TABLE IF NOT EXISTS kept (kind TEXT NOT NULL, id BLOB NOT NULL, json TEXT NOT NULL, PRIMARY KEY (kind, id)) WITHOUT ROWID;

-- The pages of the web that were read for a session, in the order in which they were read first. `page`: a number of the address.
CREATE TABLE IF NOT EXISTS sources (key INTEGER PRIMARY KEY, thing BLOB NOT NULL, page TEXT NOT NULL, json TEXT NOT NULL, UNIQUE (thing, page));
