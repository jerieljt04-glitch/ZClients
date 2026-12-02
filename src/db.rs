//! The SQLite store (2.7.0): profiles, tabs and settings, plus tables for
//! bookmarks, recent files and per-profile domain rules that later releases
//! fill in.
//!
//! For the 2.7 line, `clients.json` and `settings.json` stay as **mirrors**:
//! every save writes the JSON file first and then this store, which also
//! keeps the exact bytes it mirrored. At launch:
//!
//! * file == the mirrored bytes → the store is used;
//! * file differs but is valid → an older ZClients (rolled back to, then
//!   forward again) changed it: the file wins and is imported again;
//! * file missing, damaged or unreadable → the store is used and the file is
//!   rewritten (the damaged one is kept aside first);
//! * file written by a newer ZClients → the usual recovery dialog, as before.
//!
//! So 2.6.0 can always open the data after 2.7.0 ran, and nothing an older
//! version saves is lost. The store never decides what a page may load:
//! that stays in `policy.rs`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use uuid::Uuid;

use crate::model::{Client, ClientKind, LoadProblem, SortMode, Store, Tab, Workspace};
use crate::settings::Settings;
use crate::util;

/// Every migration, in order. `PRAGMA user_version` = how many have run.
const MIGRATIONS: &[&str] = &[include_str!("../db/migrations/0001_init.sql")];

/// The store format this build reads and writes.
pub const FORMAT: u32 = MIGRATIONS.len() as u32;

/// How many recently opened files are remembered.
const RECENT_LIMIT: i64 = 100;

const META_CLIENTS_JSON: &str = "clients_json";
const META_SETTINGS_JSON: &str = "settings_json";
const META_ACTIVE: &str = "active_client_id";
const META_SORT: &str = "sort_mode";

#[derive(Debug)]
pub enum OpenError {
    Sqlite(rusqlite::Error),
    /// Written by a newer ZClients: left untouched, this run uses the JSON files only.
    Newer(u32),
}

impl From<rusqlite::Error> for OpenError {
    fn from(e: rusqlite::Error) -> Self {
        OpenError::Sqlite(e)
    }
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Sqlite(e) => write!(f, "{e}"),
            OpenError::Newer(v) => write!(f, "it was made by a newer ZClients (format {v}, this one reads {FORMAT})"),
        }
    }
}

// ---------------------------------------------------------------------------
// Opening and migrating.
// ---------------------------------------------------------------------------

pub fn path() -> PathBuf {
    util::support_dir().join("zclients.sqlite3")
}

/// Open (creating if needed, 0600, never through a symbolic link) and bring
/// the schema up to date.
pub fn open_at(path: &Path) -> Result<Connection, OpenError> {
    use std::os::unix::fs::PermissionsExt;
    // Like `util::write_atomic`: the file itself must not be a symbolic link
    // (SQLITE_OPEN_NOFOLLOW would also refuse any linked folder above it,
    // such as /var → /private/var).
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(OpenError::Sqlite(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
            Some(format!("{} is a symbolic link", path.display())),
        )));
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut conn = Connection::open_with_flags(path, flags)?;
    // Before the first write, so the -wal and -shm files SQLite makes later
    // inherit 0600 from the database file.
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    configure(&conn)?;
    migrate(&mut conn)?;
    Ok(conn)
}

fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.busy_timeout(std::time::Duration::from_secs(3))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    // WAL for a file; an in-memory test database stays in "memory" mode.
    let _mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(())
}

/// Run every migration this database has not had yet, each in one
/// transaction together with its `user_version` bump.
pub fn migrate(conn: &mut Connection) -> Result<(), OpenError> {
    let have: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if have > FORMAT {
        return Err(OpenError::Newer(have));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(have as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as u32)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
pub fn open_memory() -> Connection {
    let mut c = Connection::open_in_memory().expect("in-memory database");
    configure(&c).expect("configure");
    migrate(&mut c).expect("migrate");
    c
}

// ---------------------------------------------------------------------------
// The app's one connection. Saves come from background threads, so it sits
// behind a mutex; a store that cannot be opened switches itself off for the
// run and the app carries on with the JSON files, exactly like 2.6.0.
// ---------------------------------------------------------------------------

enum State {
    Closed,
    Open(Box<Connection>),
    Off,
}

static DB: Mutex<State> = Mutex::new(State::Closed);

/// Run `f` on the store. `None` when the store is off or `f` failed (logged).
pub fn with<R>(f: impl FnOnce(&mut Connection) -> rusqlite::Result<R>) -> Option<R> {
    let mut g = DB.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(*g, State::Closed) {
        *g = match open_at(&path()) {
            Ok(c) => State::Open(Box::new(c)),
            Err(e) => {
                util::log(format!("the SQLite store is off for this run: {e}"));
                State::Off
            }
        };
    }
    let State::Open(conn) = &mut *g else { return None };
    match f(conn) {
        Ok(r) => Some(r),
        Err(e) => {
            util::log(format!("SQLite store: {e}"));
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Profiles and tabs.
// ---------------------------------------------------------------------------

fn uid(u: Uuid) -> String {
    u.hyphenated().to_string().to_uppercase()
}

fn parse_uid(s: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(s).map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))
}

fn kind_str(k: Option<ClientKind>) -> &'static str {
    match k {
        None => "zoho",
        Some(ClientKind::GoogleSearch) => "search",
        Some(ClientKind::Mail) => "mail",
    }
}

fn kind_from(s: &str) -> Option<ClientKind> {
    match s {
        "search" => Some(ClientKind::GoogleSearch),
        "mail" => Some(ClientKind::Mail),
        _ => None,
    }
}

fn workspace_str(w: Workspace) -> &'static str {
    match w {
        Workspace::Zoho => "zoho",
        Workspace::GoogleSearch => "googleSearch",
        Workspace::Mail => "mail",
    }
}

fn workspace_from(s: &str) -> Option<Workspace> {
    match s {
        "zoho" => Some(Workspace::Zoho),
        "googleSearch" => Some(Workspace::GoogleSearch),
        "mail" => Some(Workspace::Mail),
        _ => None,
    }
}

/// What a save writes, taken on the main thread (the store itself lives there).
pub struct StoreSnapshot {
    clients: Vec<Client>,
    active: Option<Uuid>,
    sort: SortMode,
}

impl StoreSnapshot {
    pub fn of(s: &Store) -> Self {
        StoreSnapshot { clients: s.clients.clone(), active: s.active_client_id, sort: s.sort_mode }
    }
}

fn set_meta(conn: &Connection, key: &str, value: &[u8]) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, value])?;
    Ok(())
}

fn get_meta(conn: &Connection, key: &str) -> rusqlite::Result<Option<Vec<u8>>> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()
}

/// Replace the stored profiles and tabs with `s`, in one transaction, and
/// remember `mirror` (the clients.json bytes just written). A profile that
/// is gone takes its tabs, bookmarks and domain rules with it.
pub fn save_store(conn: &mut Connection, s: &StoreSnapshot, mirror: &[u8]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    {
        let keep: HashSet<String> = s.clients.iter().map(|c| uid(c.id)).collect();
        let existing: Vec<String> = tx.prepare("SELECT id FROM profiles")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for gone in existing.iter().filter(|id| !keep.contains(*id)) {
            tx.execute("DELETE FROM profiles WHERE id = ?1", [gone])?;
        }
        tx.execute("DELETE FROM tabs", [])?;
        let mut profile = tx.prepare(
            "INSERT INTO profiles (id, name, kind, color_hex, symbol_name, data_centre, keep_signed_in, session_retention_days, sort_order, active_tab_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, kind = excluded.kind, color_hex = excluded.color_hex,
               symbol_name = excluded.symbol_name, data_centre = excluded.data_centre, keep_signed_in = excluded.keep_signed_in,
               session_retention_days = excluded.session_retention_days, sort_order = excluded.sort_order,
               active_tab_id = excluded.active_tab_id, created_at = excluded.created_at",
        )?;
        let mut tab = tx.prepare(
            "INSERT INTO tabs (id, profile_id, position, url, title, workspace, pdf_path, pdf_source_url, origin_profile_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        for (order, c) in s.clients.iter().enumerate() {
            let id = uid(c.id);
            profile.execute(params![
                id,
                c.name,
                kind_str(c.kind),
                c.color_hex,
                c.symbol_name,
                c.data_centre,
                c.keep_signed_in,
                c.session_days,
                order as i64,
                c.active_tab_id.map(uid),
                c.created_at,
            ])?;
            for (pos, t) in c.tabs.iter().enumerate() {
                tab.execute(params![uid(t.id), id, pos as i64, t.url, t.title, t.workspace.map(workspace_str), t.pdf_path, t.pdf_source_url, t.origin_client.map(uid)])?;
            }
        }
        match s.active {
            Some(a) => set_meta(&tx, META_ACTIVE, uid(a).as_bytes())?,
            None => {
                tx.execute("DELETE FROM meta WHERE key = ?1", [META_ACTIVE])?;
            }
        }
        set_meta(&tx, META_SORT, serde_json::to_string(&s.sort).unwrap_or_default().as_bytes())?;
        set_meta(&tx, META_CLIENTS_JSON, mirror)?;
    }
    tx.commit()
}

/// The stored profiles and the clients.json bytes they mirror; `None` when
/// nothing was ever imported.
pub fn load_store(conn: &Connection) -> rusqlite::Result<Option<(Store, Vec<u8>)>> {
    let Some(mirror) = get_meta(conn, META_CLIENTS_JSON)? else { return Ok(None) };
    let mut tabs: HashMap<String, Vec<Tab>> = HashMap::new();
    {
        let mut q = conn.prepare("SELECT id, profile_id, url, title, workspace, pdf_path, pdf_source_url, origin_profile_id FROM tabs ORDER BY profile_id, position")?;
        let rows = q.query_map([], |r| {
            let workspace: Option<String> = r.get(4)?;
            let origin: Option<String> = r.get(7)?;
            Ok((
                r.get::<_, String>(1)?,
                Tab {
                    id: parse_uid(&r.get::<_, String>(0)?)?,
                    url: r.get(2)?,
                    title: r.get(3)?,
                    workspace: workspace.as_deref().and_then(workspace_from),
                    pdf_path: r.get(5)?,
                    pdf_source_url: r.get(6)?,
                    origin_client: origin.as_deref().map(parse_uid).transpose()?,
                },
            ))
        })?;
        for row in rows {
            let (profile, tab) = row?;
            tabs.entry(profile).or_default().push(tab);
        }
    }
    let mut q = conn.prepare(
        "SELECT id, name, kind, color_hex, symbol_name, data_centre, keep_signed_in, session_retention_days, active_tab_id, created_at
         FROM profiles ORDER BY sort_order",
    )?;
    let clients = q
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let active: Option<String> = r.get(8)?;
            Ok(Client {
                id: parse_uid(&id)?,
                name: r.get(1)?,
                kind: kind_from(&r.get::<_, String>(2)?),
                color_hex: r.get(3)?,
                symbol_name: r.get(4)?,
                data_centre: r.get(5)?,
                keep_signed_in: r.get(6)?,
                session_days: r.get(7)?,
                active_tab_id: active.as_deref().map(parse_uid).transpose()?,
                created_at: r.get(9)?,
                tabs: tabs.remove(&id).unwrap_or_default(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut store = Store::default();
    store.clients = clients;
    store.active_client_id = get_meta(conn, META_ACTIVE)?.and_then(|b| String::from_utf8(b).ok()).and_then(|s| Uuid::parse_str(&s).ok());
    store.sort_mode = get_meta(conn, META_SORT)?.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    store.repair();
    Ok(Some((store, mirror)))
}

/// Where the profiles come from at launch (see the module notes).
pub enum Launch {
    /// The store. `file` says what to do about clients.json.
    Db { store: Store, file: FileState },
    /// clients.json, to be imported into the store.
    File(Store),
    /// Neither exists: the first launch.
    Fresh,
    /// The usual recovery dialog (no usable store to fall back on, or a
    /// newer ZClients wrote the file).
    Problem(LoadProblem),
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum FileState {
    /// It is exactly what the store mirrored.
    Current,
    /// There is none: write it again.
    Missing,
    /// Damaged or unreadable: keep it aside, then write it again.
    Unusable,
}

pub fn choose(file: std::io::Result<Vec<u8>>, stored: Option<(Store, Vec<u8>)>) -> Launch {
    match (file, stored) {
        (Ok(bytes), Some((store, mirror))) if bytes == mirror => Launch::Db { store, file: FileState::Current },
        (Ok(bytes), stored) => match crate::model::decode_store(&bytes) {
            Ok(store) => Launch::File(store),
            Err(p @ LoadProblem::FutureVersion(_)) => Launch::Problem(p),
            Err(p) => match stored {
                Some((store, _)) => {
                    util::log(format!("clients.json is unusable ({p}); using the SQLite store"));
                    Launch::Db { store, file: FileState::Unusable }
                }
                None => Launch::Problem(p),
            },
        },
        (Err(e), Some((store, _))) if e.kind() == std::io::ErrorKind::NotFound => Launch::Db { store, file: FileState::Missing },
        (Err(e), None) if e.kind() == std::io::ErrorKind::NotFound => Launch::Fresh,
        (Err(e), Some((store, _))) => {
            util::log(format!("clients.json could not be read ({e}); using the SQLite store"));
            Launch::Db { store, file: FileState::Unusable }
        }
        (Err(e), None) => Launch::Problem(LoadProblem::Unreadable(e.to_string())),
    }
}

// ---------------------------------------------------------------------------
// Settings.
// ---------------------------------------------------------------------------

/// Store `s` (and the settings.json bytes it mirrors) in one transaction.
pub fn save_settings(conn: &mut Connection, s: &Settings, mirror: &[u8]) -> rusqlite::Result<()> {
    let value = serde_json::to_value(s).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM settings", [])?;
    tx.execute("DELETE FROM site_permissions", [])?;
    tx.execute("DELETE FROM zoom_levels", [])?;
    if let Some(obj) = value.as_object() {
        for (k, v) in obj.iter().filter(|(k, _)| !matches!(k.as_str(), "downloads" | "zoom")) {
            tx.execute("INSERT INTO settings (key, value_json) VALUES (?1, ?2)", params![k, v.to_string()])?;
        }
    }
    for (origin, p) in &s.downloads {
        let p = serde_json::to_value(p).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| "ask".into());
        tx.execute("INSERT INTO site_permissions (origin, downloads) VALUES (?1, ?2)", params![origin, p])?;
    }
    for (key, factor) in &s.zoom {
        let (profile, host) = key.split_once('|').unwrap_or((key.as_str(), ""));
        tx.execute("INSERT OR REPLACE INTO zoom_levels (profile, host, factor) VALUES (?1, ?2, ?3)", params![profile, host, factor])?;
    }
    set_meta(&tx, META_SETTINGS_JSON, mirror)?;
    tx.commit()
}

/// The stored settings and the settings.json bytes they mirror.
pub fn load_settings(conn: &Connection) -> rusqlite::Result<Option<(Settings, Vec<u8>)>> {
    let Some(mirror) = get_meta(conn, META_SETTINGS_JSON)? else { return Ok(None) };
    let mut obj = serde_json::Map::new();
    let mut q = conn.prepare("SELECT key, value_json FROM settings")?;
    for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (k, v) = row?;
        if let Ok(v) = serde_json::from_str(&v) {
            obj.insert(k, v);
        }
    }
    let mut downloads = serde_json::Map::new();
    let mut q = conn.prepare("SELECT origin, downloads FROM site_permissions")?;
    for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (origin, p) = row?;
        downloads.insert(origin, serde_json::Value::String(p));
    }
    let mut zoom = BTreeMap::new();
    let mut q = conn.prepare("SELECT profile, host, factor FROM zoom_levels")?;
    for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, f64>(2)?)))? {
        let (profile, host, factor) = row?;
        let key = if host.is_empty() { profile } else { format!("{profile}|{host}") };
        zoom.insert(key, serde_json::json!(factor));
    }
    obj.insert("downloads".into(), serde_json::Value::Object(downloads));
    obj.insert("zoom".into(), serde_json::Value::Object(zoom.into_iter().collect()));
    let settings = serde_json::from_value(serde_json::Value::Object(obj)).map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))?;
    Ok(Some((settings, mirror)))
}

// ---------------------------------------------------------------------------
// Bookmarks and recent files. The tables ship now; the 3.0 chrome adds the
// screens that use them.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub id: Uuid,
    pub url: String,
    pub title: String,
}

pub fn add_bookmark(conn: &Connection, profile: Uuid, url: &str, title: &str) -> rusqlite::Result<Uuid> {
    let id = Uuid::new_v4();
    conn.execute(
        "INSERT INTO bookmarks (id, profile_id, url, title, position, created_at)
         VALUES (?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(position) + 1, 0) FROM bookmarks WHERE profile_id = ?2), ?5)",
        params![uid(id), uid(profile), url, title, crate::model::now_reference()],
    )?;
    Ok(id)
}

pub fn bookmarks(conn: &Connection, profile: Uuid) -> rusqlite::Result<Vec<Bookmark>> {
    let mut q = conn.prepare("SELECT id, url, title FROM bookmarks WHERE profile_id = ?1 ORDER BY position")?;
    q.query_map([uid(profile)], |r| Ok(Bookmark { id: parse_uid(&r.get::<_, String>(0)?)?, url: r.get(1)?, title: r.get(2)? }))?.collect()
}

/// Remove `profile`'s bookmark `id`. Another profile's bookmark is never
/// touched, whatever id the caller passes.
pub fn remove_bookmark(conn: &Connection, profile: Uuid, id: Uuid) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM bookmarks WHERE id = ?1 AND profile_id = ?2", [uid(id), uid(profile)])? > 0)
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecentFile {
    pub path: String,
    pub kind: String,
    pub profile: Option<Uuid>,
    pub source_url: Option<String>,
}

/// Remember an opened file (most recent first; the same path moves to the
/// top; only the newest `RECENT_LIMIT` are kept).
pub fn add_recent_file(conn: &mut Connection, f: &RecentFile) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM recent_files WHERE path = ?1", [&f.path])?;
    // A profile deleted meanwhile is recorded as none rather than refused.
    let profile = match f.profile.map(uid) {
        Some(p) if tx.query_row("SELECT 1 FROM profiles WHERE id = ?1", [&p], |_| Ok(())).optional()?.is_some() => Some(p),
        _ => None,
    };
    tx.execute(
        "INSERT INTO recent_files (id, path, kind, profile_id, source_url, opened_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![uid(Uuid::new_v4()), f.path, f.kind, profile, f.source_url, crate::model::now_reference()],
    )?;
    tx.execute("DELETE FROM recent_files WHERE id NOT IN (SELECT id FROM recent_files ORDER BY opened_at DESC, rowid DESC LIMIT ?1)", [RECENT_LIMIT])?;
    tx.commit()
}

pub fn recent_files(conn: &Connection, limit: i64) -> rusqlite::Result<Vec<RecentFile>> {
    let mut q = conn.prepare("SELECT path, kind, profile_id, source_url FROM recent_files ORDER BY opened_at DESC, rowid DESC LIMIT ?1")?;
    q.query_map([limit], |r| {
        let profile: Option<String> = r.get(2)?;
        Ok(RecentFile { path: r.get(0)?, kind: r.get(1)?, profile: profile.as_deref().map(parse_uid).transpose()?, source_url: r.get(3)? })
    })?
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every field of every kind of profile and tab, as 2.6.0 writes them.
    const SAMPLE: &str = r##"{"version":4,"activeClientId":"EF893E42-DD8A-4C7E-9A63-1F6C3B0E2F11","sortMode":"manual","clients":[
      {"id":"47534541-5243-4821-8000-000000000001","name":"Google Search","colorHex":"#4285f4","kind":"googleSearch","createdAt":-978307200,
       "activeTabId":"8FE3D8AB-1190-4E0C-A1C1-111111111111","tabs":[{"id":"8FE3D8AB-1190-4E0C-A1C1-111111111111","url":"https://www.google.com/","title":"Google Search","workspace":"googleSearch",
       "originClientId":"EF893E42-DD8A-4C7E-9A63-1F6C3B0E2F11"}]},
      {"id":"454D4149-4C21-2121-8000-000000000002","name":"Email","colorHex":"#d97706","kind":"mail","createdAt":-978307200,
       "activeTabId":"AAAAAAAA-0000-4000-8000-000000000001","tabs":[{"id":"AAAAAAAA-0000-4000-8000-000000000001","url":"https://mail.google.com/mail/u/0/","title":"Inbox – Gmail","workspace":"mail"}]},
      {"id":"EF893E42-DD8A-4C7E-9A63-1F6C3B0E2F11","name":"Acme — Zoho “EU”","colorHex":"#22a447","createdAt":800000000.5,"symbolName":"hammer.fill",
       "keepSignedIn":false,"sessionRetentionDays":30,"zohoDataCentre":"zoho.eu","activeTabId":"BBBBBBBB-0000-4000-8000-000000000002","tabs":[
        {"id":"BBBBBBBB-0000-4000-8000-000000000001","title":"New Tab"},
        {"id":"BBBBBBBB-0000-4000-8000-000000000002","url":"https://crm.zoho.eu/crm/org1/tab/Leads","title":"Leads - Zoho CRM"},
        {"id":"BBBBBBBB-0000-4000-8000-000000000003","url":"https://books.zoho.eu/app","title":"invoice.pdf","pdfPath":"/tmp/p/invoice.pdf","pdfSourceURL":"https://books.zoho.eu/api/v3/invoices/1.pdf"}]},
      {"id":"0F1E2D3C-4B5A-4978-8695-A4B3C2D1E0F9","name":"Beta","colorHex":"#2470dd","tabs":[]}]}"##;

    fn sample() -> Store {
        crate::model::decode_store(SAMPLE.as_bytes()).expect("sample decodes")
    }

    fn round_trip(s: &Store) -> Store {
        let mut c = open_memory();
        let mirror = s.to_json();
        save_store(&mut c, &StoreSnapshot::of(s), &mirror).expect("save");
        let (back, m) = load_store(&c).expect("load").expect("stored");
        assert_eq!(m, mirror, "the mirror is the exact bytes saved");
        back
    }

    #[test]
    fn migrations_run_once_and_set_the_format() {
        let dir = std::env::temp_dir().join(format!("zc-db-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("zclients.sqlite3");
        drop(open_at(&p).expect("first open"));
        let c = open_at(&p).expect("second open is a no-op");
        let v: u32 = c.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(v, FORMAT);
        let mode: String = c.pragma_query_value(None, "journal_mode", |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600, "private to the user");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_newer_store_is_refused_untouched() {
        let mut c = open_memory();
        c.pragma_update(None, "user_version", FORMAT + 1).unwrap();
        assert!(matches!(migrate(&mut c), Err(OpenError::Newer(v)) if v == FORMAT + 1));
    }

    #[test]
    fn opening_through_a_symbolic_link_is_refused() {
        let dir = std::env::temp_dir().join(format!("zc-db-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.sqlite3");
        drop(open_at(&real).unwrap());
        let link = dir.join("zclients.sqlite3");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(open_at(&link).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_field_round_trips_exactly() {
        let s = sample();
        let back = round_trip(&s);
        assert_eq!(back.to_json(), s.to_json());
        assert_eq!(back.active_client_id, s.active_client_id);
        assert_eq!(back.sort_mode, s.sort_mode);
    }

    #[test]
    fn ids_are_stored_upper_case_like_clients_json() {
        let mut c = open_memory();
        let s = sample();
        save_store(&mut c, &StoreSnapshot::of(&s), &s.to_json()).unwrap();
        let ids: Vec<String> = c.prepare("SELECT id FROM profiles UNION ALL SELECT id FROM tabs").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert!(ids.len() > 4);
        for id in ids {
            assert_eq!(id, id.to_uppercase());
        }
    }

    #[test]
    fn importing_twice_changes_nothing() {
        let mut c = open_memory();
        let s = sample();
        let snap = StoreSnapshot::of(&s);
        save_store(&mut c, &snap, &s.to_json()).unwrap();
        let count = |c: &Connection| -> (i64, i64) {
            (c.query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0)).unwrap(), c.query_row("SELECT COUNT(*) FROM tabs", [], |r| r.get(0)).unwrap())
        };
        let first = count(&c);
        save_store(&mut c, &snap, &s.to_json()).unwrap();
        assert_eq!(count(&c), first);
        assert_eq!(load_store(&c).unwrap().unwrap().0.to_json(), s.to_json());
    }

    #[test]
    fn a_deleted_profile_takes_its_bookmarks_and_rules_others_keep_theirs() {
        let mut c = open_memory();
        let mut s = sample();
        save_store(&mut c, &StoreSnapshot::of(&s), &s.to_json()).unwrap();
        let acme = s.clients[2].id;
        let beta = s.clients[3].id;
        add_bookmark(&c, acme, "https://crm.zoho.eu/", "CRM").unwrap();
        add_bookmark(&c, beta, "https://books.zoho.com/", "Books").unwrap();
        c.execute("INSERT INTO profile_domain_rules VALUES (?1, 'portal.acme.example', 'exact', 0)", [uid(acme)]).unwrap();
        s.clients.remove(2);
        save_store(&mut c, &StoreSnapshot::of(&s), &s.to_json()).unwrap();
        assert!(bookmarks(&c, acme).unwrap().is_empty());
        assert_eq!(bookmarks(&c, beta).unwrap().len(), 1, "an existing profile is updated in place, not re-created");
        let rules: i64 = c.query_row("SELECT COUNT(*) FROM profile_domain_rules", [], |r| r.get(0)).unwrap();
        assert_eq!(rules, 0);
    }

    #[test]
    fn a_failed_save_leaves_the_previous_store_whole() {
        let mut c = open_memory();
        let s = sample();
        save_store(&mut c, &StoreSnapshot::of(&s), &s.to_json()).unwrap();
        // Two tabs with one id: the insert fails half-way through the transaction.
        let mut bad = sample();
        let dup = bad.clients[2].tabs[0].clone();
        bad.clients[3].tabs.push(dup);
        assert!(save_store(&mut c, &StoreSnapshot::of(&bad), b"bad").is_err());
        let (back, mirror) = load_store(&c).unwrap().unwrap();
        assert_eq!(back.to_json(), s.to_json());
        assert_eq!(mirror, s.to_json(), "the mirror still names the last good save");
    }

    #[test]
    fn nothing_imported_yet_means_no_store() {
        assert!(load_store(&open_memory()).unwrap().is_none());
        assert!(load_settings(&open_memory()).unwrap().is_none());
    }

    /// `s` as the store holds it, mirroring exactly `s.to_json()`. (Each
    /// `sample()` differs: repair gives the tab-less profile a fresh tab.)
    fn stored_as(s: &Store) -> Option<(Store, Vec<u8>)> {
        let mut c = open_memory();
        save_store(&mut c, &StoreSnapshot::of(s), &s.to_json()).unwrap();
        load_store(&c).unwrap()
    }

    fn stored() -> Option<(Store, Vec<u8>)> {
        stored_as(&sample())
    }

    fn not_found() -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::from(std::io::ErrorKind::NotFound))
    }

    #[test]
    fn launch_uses_the_store_when_the_file_is_what_it_mirrored() {
        let s = sample();
        assert!(matches!(choose(Ok(s.to_json()), stored_as(&s)), Launch::Db { file: FileState::Current, .. }));
    }

    #[test]
    fn launch_imports_a_file_an_older_version_changed() {
        let base = sample();
        let mut older = crate::model::decode_store(&base.to_json()).unwrap();
        assert!(matches!(choose(Ok(older.to_json()), stored_as(&base)), Launch::Db { file: FileState::Current, .. }), "unchanged: the store");
        older.clients[3].name = "Beta (renamed in 2.6.0)".into();
        match choose(Ok(older.to_json()), stored_as(&base)) {
            Launch::File(s) => assert_eq!(s.clients[3].name, "Beta (renamed in 2.6.0)"),
            _ => panic!("the file an older version saved must win"),
        }
    }

    #[test]
    fn launch_imports_the_file_on_the_first_2_7_run() {
        assert!(matches!(choose(Ok(SAMPLE.as_bytes().to_vec()), None), Launch::File(_)));
    }

    #[test]
    fn launch_falls_back_to_the_store_for_a_missing_or_damaged_file() {
        assert!(matches!(choose(not_found(), stored()), Launch::Db { file: FileState::Missing, .. }));
        assert!(matches!(choose(Ok(b"{\"version\":4,\"clients\":[{".to_vec()), stored()), Launch::Db { file: FileState::Unusable, .. }));
        let denied = Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(matches!(choose(denied, stored()), Launch::Db { file: FileState::Unusable, .. }));
    }

    #[test]
    fn launch_without_a_store_behaves_like_2_6() {
        assert!(matches!(choose(not_found(), None), Launch::Fresh));
        assert!(matches!(choose(Ok(b"not json".to_vec()), None), Launch::Problem(LoadProblem::Corrupt(_))));
        let denied = Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(matches!(choose(denied, None), Launch::Problem(LoadProblem::Unreadable(_))));
    }

    #[test]
    fn a_file_from_a_newer_version_is_never_overridden_by_the_store() {
        let newer = br#"{"version":99,"clients":[]}"#.to_vec();
        assert!(matches!(choose(Ok(newer), stored()), Launch::Problem(LoadProblem::FutureVersion(99))));
    }

    #[test]
    fn settings_round_trip_exactly() {
        let mut c = open_memory();
        let mut s = Settings { developer_mode: true, control_a_selects_all: false, appearance: crate::settings::Appearance::Dark, ..Settings::default() };
        s.downloads.insert("https://crm.zoho.com".into(), crate::settings::SitePermission::Allow);
        s.downloads.insert("https://workdrive.zoho.eu".into(), crate::settings::SitePermission::Block);
        s.zoom.insert("ef893e42-dd8a-4c7e-9a63-1f6c3b0e2f11|crm.zoho.eu".into(), 1.25);
        s.zoom.insert("ef893e42-dd8a-4c7e-9a63-1f6c3b0e2f11|books.zoho.eu".into(), 0.9);
        let mirror = serde_json::to_vec_pretty(&s).unwrap();
        save_settings(&mut c, &s, &mirror).unwrap();
        let (back, m) = load_settings(&c).unwrap().unwrap();
        assert_eq!(back, s);
        assert_eq!(m, mirror);
        save_settings(&mut c, &Settings::default(), b"{}").unwrap();
        assert_eq!(load_settings(&c).unwrap().unwrap().0, Settings::default(), "a save replaces, never merges");
    }

    #[test]
    fn bookmarks_keep_their_order_per_profile() {
        let mut c = open_memory();
        let s = sample();
        save_store(&mut c, &StoreSnapshot::of(&s), &s.to_json()).unwrap();
        let p = s.clients[2].id;
        let a = add_bookmark(&c, p, "https://crm.zoho.eu/", "CRM").unwrap();
        add_bookmark(&c, p, "https://books.zoho.eu/", "Books").unwrap();
        assert_eq!(bookmarks(&c, p).unwrap().iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["CRM", "Books"]);
        assert!(remove_bookmark(&c, p, a).unwrap());
        assert!(!remove_bookmark(&c, p, a).unwrap());
        assert_eq!(bookmarks(&c, p).unwrap().len(), 1);
        assert!(add_bookmark(&c, Uuid::new_v4(), "https://x.zoho.com/", "X").is_err(), "a bookmark needs a real profile");
    }

    #[test]
    fn a_bookmark_is_only_removed_by_its_own_profile() {
        let mut c = open_memory();
        let s = sample();
        save_store(&mut c, &StoreSnapshot::of(&s), &s.to_json()).unwrap();
        let (owner, other) = (s.clients[2].id, s.clients[3].id);
        let b = add_bookmark(&c, owner, "https://crm.zoho.eu/", "CRM").unwrap();
        assert!(!remove_bookmark(&c, other, b).unwrap(), "another profile cannot remove it");
        assert!(!remove_bookmark(&c, Uuid::new_v4(), b).unwrap(), "nor can an unknown profile");
        assert_eq!(bookmarks(&c, owner).unwrap().len(), 1, "still there");
        assert!(remove_bookmark(&c, owner, b).unwrap());
        assert!(bookmarks(&c, owner).unwrap().is_empty());
    }

    #[test]
    fn recent_files_are_newest_first_unique_and_capped() {
        let mut c = open_memory();
        let s = sample();
        save_store(&mut c, &StoreSnapshot::of(&s), &s.to_json()).unwrap();
        let f = |n: i64, profile: Option<Uuid>| RecentFile { path: format!("/tmp/f{n}.pdf"), kind: "pdf".into(), profile, source_url: None };
        for n in 0..RECENT_LIMIT + 20 {
            add_recent_file(&mut c, &f(n, Some(s.clients[2].id))).unwrap();
        }
        add_recent_file(&mut c, &f(30, None)).unwrap();
        add_recent_file(&mut c, &f(999, Some(Uuid::new_v4()))).unwrap();
        let all = recent_files(&c, 1000).unwrap();
        assert_eq!(all.len() as i64, RECENT_LIMIT);
        assert_eq!(all[0].path, "/tmp/f999.pdf");
        assert_eq!(all[0].profile, None, "an unknown profile is recorded as none");
        assert_eq!(all[1].path, "/tmp/f30.pdf", "opening a file again moves it to the top");
        assert_eq!(all.iter().filter(|r| r.path == "/tmp/f30.pdf").count(), 1);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn text() -> impl Strategy<Value = String> {
            prop_oneof![".{0,40}", "[a-zA-Z0-9 —“”'\"\\\\|/<>&\u{0}-\u{1f}]{0,20}"]
        }

        fn tab() -> impl Strategy<Value = Tab> {
            (
                proptest::option::of(text()),
                text(),
                proptest::option::of(prop_oneof![Just(Workspace::Zoho), Just(Workspace::GoogleSearch), Just(Workspace::Mail)]),
                proptest::option::of(text()),
            )
                .prop_map(|(url, title, workspace, pdf)| Tab {
                    id: Uuid::new_v4(),
                    url,
                    title,
                    workspace,
                    pdf_path: pdf.clone(),
                    pdf_source_url: pdf,
                    origin_client: None,
                })
        }

        fn client() -> impl Strategy<Value = Client> {
            (
                text(),
                text(),
                proptest::collection::vec(tab(), 0..5),
                proptest::option::of(any::<bool>()),
                proptest::option::of(1u32..=400),
                proptest::option::of(-1e9f64..1e9),
                proptest::option::of(text()),
            )
                .prop_map(|(name, color, tabs, keep, days, created, dc)| {
                    let active = tabs.first().map(|t| t.id);
                    Client {
                        id: Uuid::new_v4(),
                        name,
                        color_hex: color,
                        tabs,
                        active_tab_id: active,
                        kind: None,
                        created_at: created,
                        symbol_name: dc.clone(),
                        keep_signed_in: keep,
                        session_days: days,
                        data_centre: dc,
                    }
                })
        }

        proptest! {
            #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]
            #[test]
            fn any_store_round_trips(clients in proptest::collection::vec(client(), 0..6)) {
                let mut s = Store::default();
                s.clients = clients;
                s.repair();
                let back = round_trip(&s);
                prop_assert_eq!(back.to_json(), s.to_json());
            }
        }
    }
}
