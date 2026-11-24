-- ZClients store, format 1 (2.7.0).
--
-- Applied by src/db.rs inside one transaction, then PRAGMA user_version = 1.
-- Never edit a migration that has shipped: add 0002_….sql instead.

-- Ids are the upper-case UUID strings clients.json uses. A profile id is also
-- its WebKit data-store id: it never changes.
CREATE TABLE profiles (
  id                     TEXT PRIMARY KEY,
  name                   TEXT NOT NULL,
  kind                   TEXT NOT NULL CHECK (kind IN ('zoho', 'search', 'mail')),
  color_hex              TEXT NOT NULL,
  symbol_name            TEXT,
  data_centre            TEXT,                 -- 'zoho.com', 'zoho.eu', … (learned or set)
  keep_signed_in         INTEGER,              -- NULL = the default (on)
  session_retention_days INTEGER,
  sort_order             INTEGER NOT NULL,
  active_tab_id          TEXT,
  created_at             REAL                  -- seconds since 2001-01-01 (Swift reference date)
) STRICT;

CREATE TABLE tabs (
  id                TEXT PRIMARY KEY,
  profile_id        TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  position          INTEGER NOT NULL,
  url               TEXT,                      -- NULL = the Zoho app launcher
  title             TEXT NOT NULL,
  workspace         TEXT CHECK (workspace IN ('zoho', 'googleSearch', 'mail')),
  pdf_path          TEXT,
  pdf_source_url    TEXT,
  origin_profile_id TEXT
) STRICT;
CREATE INDEX tabs_by_profile ON tabs(profile_id, position);

-- Extra hosts one profile may open, on top of the built-in Zoho rules in
-- policy.rs. Additions only; checked by policy.rs, never here. (No UI yet.)
CREATE TABLE profile_domain_rules (
  profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  host       TEXT NOT NULL,
  scope      TEXT NOT NULL CHECK (scope IN ('exact', 'subdomains')),
  added_at   REAL NOT NULL,
  PRIMARY KEY (profile_id, host)
) STRICT;

CREATE TABLE bookmarks (
  id         TEXT PRIMARY KEY,
  profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  url        TEXT NOT NULL,
  title      TEXT NOT NULL,
  position   INTEGER NOT NULL,
  created_at REAL NOT NULL
) STRICT;
CREATE INDEX bookmarks_by_profile ON bookmarks(profile_id, position);

CREATE TABLE recent_files (
  id         TEXT PRIMARY KEY,
  path       TEXT NOT NULL,
  kind       TEXT NOT NULL,                    -- 'pdf', 'image', 'video', 'audio', 'document', …
  profile_id TEXT REFERENCES profiles(id) ON DELETE SET NULL,
  source_url TEXT,
  opened_at  REAL NOT NULL
) STRICT;
CREATE INDEX recent_files_by_time ON recent_files(opened_at DESC);

-- settings.json, split up.
CREATE TABLE settings (
  key        TEXT PRIMARY KEY,
  value_json TEXT NOT NULL
) STRICT;

CREATE TABLE site_permissions (
  origin    TEXT PRIMARY KEY,                  -- 'https://crm.zoho.com'
  downloads TEXT NOT NULL CHECK (downloads IN ('ask', 'allow', 'block'))
) STRICT;

CREATE TABLE zoom_levels (
  profile TEXT NOT NULL,                       -- the profile UUID as settings.json writes it
  host    TEXT NOT NULL,
  factor  REAL NOT NULL,
  PRIMARY KEY (profile, host)
) STRICT;

-- Store-wide values: the active profile, the sort mode, and the exact bytes of
-- clients.json / settings.json as this store last wrote them (a different file
-- at launch means an older ZClients changed it; it is imported again).
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value BLOB NOT NULL
) STRICT;
