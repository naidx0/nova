-- A page carries the totals of all sources. Count each combination once, in the transaction that changed it.
CREATE INDEX IF NOT EXISTS talks_direction ON talks(mine, at) WHERE stand < 2;
CREATE INDEX IF NOT EXISTS talks_sent ON talks(at) WHERE mine = 1;
CREATE INDEX IF NOT EXISTS talks_brief ON talks(feed, at) WHERE stand < 2 AND waits = 0 AND worth = 1 AND brief = 1;
CREATE INDEX IF NOT EXISTS entries_received ON entries(feed, at) WHERE mine = 0;
CREATE TABLE IF NOT EXISTS counts (
    feed TEXT, stand INTEGER, waits INTEGER, bulk INTEGER, machine INTEGER, worth INTEGER, brief INTEGER, mine INTEGER, n INTEGER,
    PRIMARY KEY (feed, stand, waits, bulk, machine, worth, brief, mine)
) WITHOUT ROWID;
BEGIN;
INSERT INTO counts SELECT feed, stand, waits, bulk, machine, worth, brief, mine, count(*) FROM talks
    WHERE NOT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'count_added')
    GROUP BY feed, stand, waits, bulk, machine, worth, brief, mine;
CREATE TRIGGER IF NOT EXISTS count_added AFTER INSERT ON talks BEGIN
    INSERT INTO counts VALUES (new.feed,new.stand,new.waits,new.bulk,new.machine,new.worth,new.brief,new.mine,1)
        ON CONFLICT DO UPDATE SET n = n+1;
END;
CREATE TRIGGER IF NOT EXISTS count_gone AFTER DELETE ON talks BEGIN
    UPDATE counts SET n = n-1 WHERE (feed,stand,waits,bulk,machine,worth,brief,mine) =
        (old.feed,old.stand,old.waits,old.bulk,old.machine,old.worth,old.brief,old.mine);
END;
CREATE TRIGGER IF NOT EXISTS count_changed AFTER UPDATE ON talks WHEN
    (old.feed,old.stand,old.waits,old.bulk,old.machine,old.worth,old.brief,old.mine) <>
    (new.feed,new.stand,new.waits,new.bulk,new.machine,new.worth,new.brief,new.mine) BEGIN
    UPDATE counts SET n = n-1 WHERE (feed,stand,waits,bulk,machine,worth,brief,mine) =
        (old.feed,old.stand,old.waits,old.bulk,old.machine,old.worth,old.brief,old.mine);
    INSERT INTO counts VALUES (new.feed,new.stand,new.waits,new.bulk,new.machine,new.worth,new.brief,new.mine,1)
        ON CONFLICT DO UPDATE SET n = n+1;
END;
COMMIT;
