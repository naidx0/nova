//! Shared sheets (#1677): a grid everyone in a trusted chat edits, in the same Yrs doc, store row and transport as a
//! shared doc ([`crate::docs`]). Rows and columns are lists of ids, and a cell is keyed by its row and column ids, not
//! their positions: two people inserting or deleting rows at once still converge, and a value stays in its row
//! wherever that row moves. Two writes to one cell at once settle the same way on every machine (last writer by
//! Yrs's order). The kept text is the grid as tab-separated lines, so the library finds a sheet by what it holds.
use crate::docs::{load, save, META};
use sequence_core::store::Store;
use yrs::{Any, Array, ArrayRef, Doc, Map, MapRef, Out, ReadTxn, Transact, TransactionMut};

/// `shared_docs.kind` of a sheet, also kept in the doc (`meta.kind`) so it syncs.
pub const KIND: &str = "sheet";
/// The most rows and columns a sheet holds, and the longest value of one cell (characters).
pub const MAX_ROWS: u32 = 10_000;
pub const MAX_COLS: u32 = 702;
pub const MAX_VALUE: usize = 50_000;

const ROWS: &str = "rows";
const COLS: &str = "cols";
const CELLS: &str = "cells";

/// Rows or columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Row,
    Col,
}

impl Axis {
    pub fn parse(s: &str) -> Result<Axis, String> {
        match s {
            "row" => Ok(Axis::Row),
            "col" => Ok(Axis::Col),
            _ => Err(format!("{s} is not row or col")),
        }
    }
}

struct Grid {
    rows: ArrayRef,
    cols: ArrayRef,
    cells: MapRef,
}

impl Grid {
    fn of(doc: &Doc) -> Grid {
        Grid {
            rows: doc.get_or_insert_array(ROWS),
            cols: doc.get_or_insert_array(COLS),
            cells: doc.get_or_insert_map(CELLS),
        }
    }

    fn line(&self, axis: Axis) -> &ArrayRef {
        match axis {
            Axis::Row => &self.rows,
            Axis::Col => &self.cols,
        }
    }

    fn ids(&self, txn: &impl ReadTxn, axis: Axis) -> Vec<String> {
        self.line(axis)
            .iter(txn)
            .filter_map(|o| match o {
                Out::Any(Any::String(s)) => Some(s.to_string()),
                _ => None,
            })
            .collect()
    }

    fn insert(
        &self,
        txn: &mut TransactionMut,
        axis: Axis,
        at: u32,
        count: u32,
    ) -> Result<(), String> {
        let (len, max) = (
            self.line(axis).len(txn),
            [MAX_ROWS, MAX_COLS][axis as usize],
        );
        if count == 0 || len + count > max {
            return Err(format!("a sheet holds 1 to {max} of those"));
        }
        for i in 0..count {
            self.line(axis).insert(txn, at.min(len) + i, new_id());
        }
        Ok(())
    }

    fn rows(&self, txn: &impl ReadTxn) -> Vec<Vec<String>> {
        let (rows, cols) = (self.ids(txn, Axis::Row), self.ids(txn, Axis::Col));
        rows.iter()
            .map(|r| {
                cols.iter()
                    .map(|c| match self.cells.get(txn, &format!("{r}:{c}")) {
                        Some(Out::Any(Any::String(v))) => v.to_string(),
                        _ => String::new(),
                    })
                    .collect()
            })
            .collect()
    }
}

/// An id no other machine makes: 8 random bytes in hex.
fn new_id() -> String {
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).expect("the OS random source");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The grid of `doc` as tab-separated lines (a tab or line break inside a value becomes a space).
pub(crate) fn tsv(doc: &Doc) -> String {
    let g = Grid::of(doc);
    let rows = g.rows(&doc.transact());
    let clean = |v: &String| v.replace(['\t', '\n', '\r'], " ");
    rows.iter()
        .map(|r| r.iter().map(clean).collect::<Vec<_>>().join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Change sheet `uid` with `f` and keep it; returns the update to send the chat.
fn change(
    store: &Store,
    uid: &str,
    now: i64,
    f: impl FnOnce(&Grid, &mut TransactionMut) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let prior = store
        .doc(uid)
        .map_err(|e| e.to_string())?
        .ok_or("no such sheet")?;
    if prior.kind != KIND {
        return Err("that doc is not a sheet".into());
    }
    let doc = load(&prior.state)?;
    let g = Grid::of(&doc);
    let update = {
        let mut txn = doc.transact_mut();
        f(&g, &mut txn)?;
        txn.encode_update_v1()
    };
    save(
        store,
        uid,
        &prior.chat,
        &prior.title,
        &doc,
        Some(&prior),
        now,
    )?;
    Ok(update)
}

/// A new sheet `uid` of `chat`, `rows` by `cols` and empty. Returns the update to send the chat.
pub fn create(
    store: &Store,
    uid: &str,
    chat: &str,
    title: &str,
    (rows, cols): (u32, u32),
    now: i64,
) -> Result<Vec<u8>, String> {
    if store.doc(uid).map_err(|e| e.to_string())?.is_some() {
        return Err("that doc is already there".into());
    }
    let doc = load(&[])?;
    let (g, meta) = (Grid::of(&doc), doc.get_or_insert_map(META));
    let update = {
        let mut txn = doc.transact_mut();
        meta.insert(&mut txn, "kind", KIND);
        g.insert(&mut txn, Axis::Row, 0, rows)?;
        g.insert(&mut txn, Axis::Col, 0, cols)?;
        txn.encode_update_v1()
    };
    save(store, uid, chat, title, &doc, None, now)?;
    Ok(update)
}

/// Cell (`row`, `col`) of sheet `uid` holds `value` now ("" empties it).
pub fn set(
    store: &Store,
    uid: &str,
    (row, col): (u32, u32),
    value: &str,
    now: i64,
) -> Result<Vec<u8>, String> {
    if value.chars().count() > MAX_VALUE {
        return Err(format!("a cell holds at most {MAX_VALUE} characters"));
    }
    change(store, uid, now, |g, txn| {
        let (r, c) = (g.ids(txn, Axis::Row), g.ids(txn, Axis::Col));
        let (Some(r), Some(c)) = (r.get(row as usize), c.get(col as usize)) else {
            return Err("that cell is outside the sheet".into());
        };
        let key = format!("{r}:{c}");
        if value.is_empty() {
            g.cells.remove(txn, &key);
        } else {
            g.cells.insert(txn, key, value);
        }
        Ok(())
    })
}

/// `count` new empty rows or columns at `at` (past the end appends).
pub fn insert(
    store: &Store,
    uid: &str,
    axis: Axis,
    at: u32,
    count: u32,
    now: i64,
) -> Result<Vec<u8>, String> {
    change(store, uid, now, |g, txn| g.insert(txn, axis, at, count))
}

/// Delete `count` rows or columns from `at`, and the cells in them.
pub fn delete(
    store: &Store,
    uid: &str,
    axis: Axis,
    at: u32,
    count: u32,
    now: i64,
) -> Result<Vec<u8>, String> {
    change(store, uid, now, |g, txn| {
        let ids = g.ids(txn, axis);
        let end = at.saturating_add(count) as usize;
        if count == 0 || end > ids.len() {
            return Err("those are outside the sheet".into());
        }
        let gone = &ids[at as usize..end];
        let doomed: Vec<String> = g
            .cells
            .keys(txn)
            .filter(|k| {
                let (r, c) = k.split_once(':').unwrap_or_default();
                gone.iter().any(|x| x == [r, c][axis as usize])
            })
            .map(String::from)
            .collect();
        for k in doomed {
            g.cells.remove(txn, &k);
        }
        g.line(axis).remove_range(txn, at, count);
        Ok(())
    })
}

/// Sheet `uid` as rows of cell values.
pub fn read(store: &Store, uid: &str) -> Result<Vec<Vec<String>>, String> {
    let d = store
        .doc(uid)
        .map_err(|e| e.to_string())?
        .ok_or("no such sheet")?;
    if d.kind != KIND {
        return Err("that doc is not a sheet".into());
    }
    let doc = load(&d.state)?;
    let g = Grid::of(&doc);
    let rows = g.rows(&doc.transact());
    Ok(rows)
}

impl crate::Api {
    /// `sheet_create`: a new shared sheet in peer chat `chat`, `rows` by `cols` and empty; everyone in the chat edits
    /// it. Returns its uid.
    pub fn sheet_create(
        &self,
        chat: String,
        title: String,
        rows: u32,
        cols: u32,
    ) -> crate::R<String> {
        let uid = format!("sheet-{}{}", new_id(), new_id());
        let now = crate::peers::commands::now_ms();
        let update = create(
            &self.store.lock().unwrap(),
            &uid,
            &chat,
            &title,
            (rows, cols),
            now,
        )?;
        self.doc_send(&uid, update, now)?;
        Ok(uid)
    }

    /// `sheet_set`: cell (`row`, `col`) of sheet `uid` holds `value` ("" empties it); the chat gets it.
    pub fn sheet_set(&self, uid: String, row: u32, col: u32, value: String) -> crate::R<()> {
        let now = crate::peers::commands::now_ms();
        let update = set(&self.store.lock().unwrap(), &uid, (row, col), &value, now)?;
        self.doc_send(&uid, update, now)
    }

    /// `sheet_insert`: `count` empty rows (`axis` "row") or columns ("col") at `at`; the chat gets them.
    pub fn sheet_insert(&self, uid: String, axis: String, at: u32, count: u32) -> crate::R<()> {
        let now = crate::peers::commands::now_ms();
        let update = insert(
            &self.store.lock().unwrap(),
            &uid,
            Axis::parse(&axis)?,
            at,
            count,
            now,
        )?;
        self.doc_send(&uid, update, now)
    }

    /// `sheet_delete`: delete `count` rows or columns from `at`, with their cells; the chat gets it.
    pub fn sheet_delete(&self, uid: String, axis: String, at: u32, count: u32) -> crate::R<()> {
        let now = crate::peers::commands::now_ms();
        let update = delete(
            &self.store.lock().unwrap(),
            &uid,
            Axis::parse(&axis)?,
            at,
            count,
            now,
        )?;
        self.doc_send(&uid, update, now)
    }

    /// `sheet_read`: sheet `uid` as rows of cell values.
    pub fn sheet_read(&self, uid: String) -> crate::R<Vec<Vec<String>>> {
        read(&self.store.lock().unwrap(), &uid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docs::{apply, diff, state_vector};

    fn swap(from: &Store, to: &Store, uid: &str) {
        let u = diff(from, uid, &state_vector(to, uid).unwrap()).unwrap();
        apply(to, uid, "chat-1", "Budget", &u, 9).unwrap();
    }

    #[test]
    fn two_machines_write_cells_at_once_and_read_the_same_grid() {
        let (a, b) = (Store::memory_db().unwrap(), Store::memory_db().unwrap());
        let first = create(&a, "s1", "chat-1", "Budget", (2, 2), 1).unwrap();
        apply(&b, "s1", "chat-1", "Budget", &first, 2).unwrap();
        let on_b = b.doc("s1").unwrap().unwrap();
        assert_eq!(
            on_b.kind, KIND,
            "a machine that first hears of it from an update files it as a sheet"
        );
        assert_eq!(read(&b, "s1").unwrap(), [["", ""], ["", ""]]);
        // Apart: Ada fills the first row, Bo the second, and both write one cell.
        set(&a, "s1", (0, 0), "Rent", 3).unwrap();
        set(&a, "s1", (0, 1), "1200", 3).unwrap();
        set(&b, "s1", (1, 0), "Food", 3).unwrap();
        set(&b, "s1", (1, 1), "300", 3).unwrap();
        set(&a, "s1", (1, 1), "350", 4).unwrap();
        swap(&a, &b, "s1");
        swap(&b, &a, "s1");
        let (ga, gb) = (read(&a, "s1").unwrap(), read(&b, "s1").unwrap());
        assert_eq!(
            ga, gb,
            "both machines read the same grid, the one cell both wrote included"
        );
        assert_eq!(ga[0], ["Rent", "1200"]);
        assert_eq!(ga[1][0], "Food");
        // Emptying a cell removes it; the kept text is the grid, so the library finds the sheet by a value.
        set(&a, "s1", (0, 1), "", 5).unwrap();
        swap(&a, &b, "s1");
        assert_eq!(
            b.doc("s1").unwrap().unwrap().text,
            format!("Rent\t\nFood\t{}", ga[1][1])
        );
        assert_eq!(b.docs(None, "Rent").unwrap().len(), 1);
    }

    #[test]
    fn two_machines_edit_rows_and_cells_at_once_and_read_the_same_grid() {
        let (a, b) = (Store::memory_db().unwrap(), Store::memory_db().unwrap());
        let first = create(&a, "s1", "chat-1", "Budget", (2, 2), 1).unwrap();
        apply(&b, "s1", "chat-1", "Budget", &first, 2).unwrap();
        let on_b = b.doc("s1").unwrap().unwrap();
        assert_eq!(
            on_b.kind, KIND,
            "a machine that first hears of it from an update files it as a sheet"
        );
        assert_eq!(read(&b, "s1").unwrap(), [["", ""], ["", ""]]);
        // Apart: Ada fills a row while Bo inserts a row above it and writes there.
        set(&a, "s1", (0, 0), "Rent", 3).unwrap();
        set(&a, "s1", (0, 1), "1200", 3).unwrap();
        insert(&b, "s1", Axis::Row, 0, 1, 3).unwrap();
        set(&b, "s1", (0, 0), "Item", 3).unwrap();
        set(&b, "s1", (0, 1), "Cost", 3).unwrap();
        // And Ada deletes the last row while Bo writes in it: the row is gone on both.
        set(&b, "s1", (2, 0), "Food", 4).unwrap();
        delete(&a, "s1", Axis::Row, 1, 1, 4).unwrap();
        swap(&a, &b, "s1");
        swap(&b, &a, "s1");
        let (ga, gb) = (read(&a, "s1").unwrap(), read(&b, "s1").unwrap());
        assert_eq!(ga, gb, "both machines read the same grid");
        assert_eq!(ga, [["Item", "Cost"], ["Rent", "1200"]]);
        // A column moves its values with it; emptying a cell removes it.
        insert(&a, "s1", Axis::Col, 0, 1, 5).unwrap();
        set(&a, "s1", (1, 2), "", 5).unwrap();
        swap(&a, &b, "s1");
        assert_eq!(
            read(&b, "s1").unwrap(),
            [["", "Item", "Cost"], ["", "Rent", ""]]
        );
        // The kept text is the grid, so the library finds the sheet by a value.
        assert_eq!(b.doc("s1").unwrap().unwrap().text, "\tItem\tCost\n\tRent\t");
        assert_eq!(b.docs(None, "Rent").unwrap().len(), 1);
    }

    #[test]
    fn the_api_makes_and_edits_a_sheet_that_waits_to_go_out_whole() {
        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        let api = crate::Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: std::path::PathBuf::new(),
            runs: std::sync::Arc::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let uid = api
            .sheet_create("chat-1".into(), "Budget".into(), 1, 2)
            .unwrap();
        api.sheet_set(uid.clone(), 0, 1, "42".into()).unwrap();
        api.sheet_insert(uid.clone(), "row".into(), 1, 1).unwrap();
        api.sheet_delete(uid.clone(), "col".into(), 0, 1).unwrap();
        assert_eq!(api.sheet_read(uid.clone()).unwrap(), [["42"], [""]]);
        assert!(
            api.doc_edit(uid.clone(), 0, 0, "x".into()).is_err(),
            "a sheet is edited by cell"
        );
        let unsent = api.store.lock().unwrap().docs_unsent().unwrap();
        assert_eq!(
            unsent.iter().map(|d| d.uid.as_str()).collect::<Vec<_>>(),
            [uid.as_str()]
        );
    }

    #[test]
    fn a_sheet_refuses_what_it_cannot_hold() {
        let s = Store::memory_db().unwrap();
        create(&s, "s1", "chat-1", "T", (1, 1), 1).unwrap();
        assert!(
            create(&s, "s1", "chat-1", "T", (1, 1), 1).is_err(),
            "not twice"
        );
        assert!(create(&s, "s2", "chat-1", "T", (MAX_ROWS + 1, 1), 1).is_err());
        assert!(create(&s, "s3", "chat-1", "T", (1, 0), 1).is_err());
        assert!(set(&s, "s1", (1, 0), "x", 2).is_err(), "outside");
        assert!(set(&s, "s1", (0, 0), &"x".repeat(MAX_VALUE + 1), 2).is_err());
        assert!(delete(&s, "s1", Axis::Col, 0, 2, 2).is_err());
        assert!(insert(&s, "s1", Axis::Col, 0, MAX_COLS, 2).is_err());
        assert!(Axis::parse("cell").is_err());
        crate::docs::edit(&s, "d1", "chat-1", "Notes", 0, 0, "text", 1).unwrap();
        assert!(
            set(&s, "d1", (0, 0), "x", 2).is_err(),
            "a text doc is not a sheet"
        );
        assert!(read(&s, "d1").is_err());
        assert_eq!(s.doc("d1").unwrap().unwrap().kind, "markdown");
    }
}
