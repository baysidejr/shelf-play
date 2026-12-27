-- Reference schema v1 for one per-user library. Requires SQLite 3.38+ with JSON.
-- One writer. Set foreign_keys, recursive_triggers and busy_timeout on every connection.
-- Opaque text IDs. All *_ms timestamps are UTC Unix milliseconds. No credentials or raw tags.
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
PRAGMA recursive_triggers = ON;
PRAGMA busy_timeout = 3000;
BEGIN IMMEDIATE;

CREATE TABLE profiles (
  id TEXT PRIMARY KEY, name TEXT NOT NULL
) STRICT;
CREATE TABLE works (
  id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('game','movie')),
  title TEXT NOT NULL, sort_title TEXT NOT NULL, UNIQUE(id,kind)
) STRICT;
CREATE INDEX works_browse ON works(kind,sort_title,id);
CREATE TABLE editions (
  id TEXT PRIMARY KEY, work_id TEXT NOT NULL REFERENCES works(id),
  label TEXT NOT NULL, UNIQUE(id,work_id)
) STRICT;
CREATE INDEX editions_work ON editions(work_id);
-- work_id is repeated to enforce ownership across pins, mappings and launches.
CREATE TABLE sources (
  id TEXT PRIMARY KEY, edition_id TEXT NOT NULL, work_id TEXT NOT NULL,
  provider TEXT NOT NULL CHECK(provider IN ('gog','steam','file','disc','cartridge')),
  external_id TEXT NOT NULL, UNIQUE(provider,external_id),
  UNIQUE(id,work_id), UNIQUE(id,work_id,provider),
  FOREIGN KEY(edition_id,work_id) REFERENCES editions(id,work_id)
) STRICT;
CREATE INDEX sources_work ON sources(work_id,provider);
CREATE TABLE preferences (
  profile_id TEXT NOT NULL REFERENCES profiles(id), work_id TEXT NOT NULL REFERENCES works(id),
  provider TEXT NOT NULL CHECK(provider IN ('gog','steam','file','disc','cartridge')),
  source_id TEXT, PRIMARY KEY(profile_id,work_id),
  FOREIGN KEY(source_id,work_id,provider) REFERENCES sources(id,work_id,provider)
) STRICT;
CREATE TABLE nfc_mappings (
  profile_id TEXT NOT NULL REFERENCES profiles(id), tag_digest TEXT NOT NULL,
  work_id TEXT NOT NULL REFERENCES works(id), source_id TEXT,
  PRIMARY KEY(profile_id,tag_digest),
  FOREIGN KEY(source_id,work_id) REFERENCES sources(id,work_id)
) STRICT;
-- Only the host registers trusted devices. Roots are resolved at use, never by drive letter.
CREATE TABLE trusted_cartridges (
  id TEXT PRIMARY KEY, device_ref TEXT NOT NULL UNIQUE, manifest_digest TEXT NOT NULL,
  approved_ms INTEGER NOT NULL, revoked_ms INTEGER CHECK(revoked_ms>=approved_ms)
) STRICT;
-- Rust additionally checks canonical containment, symlinks, mount identity and trust on use.
CREATE TABLE installations (
  id TEXT PRIMARY KEY, source_id TEXT NOT NULL REFERENCES sources(id),
  root_ref TEXT NOT NULL, cartridge_id TEXT REFERENCES trusted_cartridges(id),
  relative_path TEXT NOT NULL CHECK(length(relative_path)>0 AND relative_path NOT GLOB '/*'
    AND instr(relative_path,':')=0 AND instr(relative_path,char(92))=0
    AND instr('/'||relative_path||'/','/../')=0),
  available INTEGER NOT NULL DEFAULT 0 CHECK(available IN (0,1)),
  UNIQUE(source_id,root_ref,relative_path), UNIQUE(id,source_id)
) STRICT;
CREATE INDEX installations_cartridge ON installations(cartridge_id);
CREATE TABLE assets (
  id TEXT PRIMARY KEY, digest TEXT NOT NULL UNIQUE, media_type TEXT NOT NULL,
  byte_count INTEGER NOT NULL CHECK(byte_count>=0)
) STRICT;
-- Resolve asset files from a managed root and digest. History references asset IDs in JSON.
CREATE TABLE work_assets (
  work_id TEXT NOT NULL REFERENCES works(id), role TEXT NOT NULL,
  asset_id TEXT NOT NULL REFERENCES assets(id), PRIMARY KEY(work_id,role,asset_id)
) STRICT;

CREATE TABLE jobs (
  id TEXT PRIMARY KEY, profile_id TEXT REFERENCES profiles(id),
  kind TEXT NOT NULL, source_id TEXT REFERENCES sources(id), idempotency_key TEXT NOT NULL UNIQUE,
  state TEXT NOT NULL, progress_pct INTEGER CHECK(progress_pct BETWEEN 0 AND 100),
  details_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(details_json)),
  error_code TEXT, updated_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX jobs_pending ON jobs(state,updated_ms,id);
-- Check request_digest on key reuse. Anchors contain semantic route and focus IDs only.
CREATE TABLE launch_intents (
  id TEXT PRIMARY KEY, profile_id TEXT NOT NULL REFERENCES profiles(id),
  idempotency_key TEXT NOT NULL, request_digest TEXT NOT NULL,
  origin TEXT NOT NULL, work_id TEXT NOT NULL REFERENCES works(id),
  source_id TEXT, installation_id TEXT CHECK(installation_id IS NULL OR source_id IS NOT NULL),
  state TEXT NOT NULL, return_anchor_json TEXT CHECK(json_valid(return_anchor_json) OR return_anchor_json IS NULL),
  error_code TEXT, created_ms INTEGER NOT NULL, updated_ms INTEGER NOT NULL,
  UNIQUE(profile_id,idempotency_key),
  FOREIGN KEY(source_id,work_id) REFERENCES sources(id,work_id),
  FOREIGN KEY(installation_id,source_id) REFERENCES installations(id,source_id)
) STRICT;
CREATE INDEX launch_recent ON launch_intents(profile_id,updated_ms DESC,id);
CREATE INDEX launch_recovery ON launch_intents(state,updated_ms);

-- Insert history with NULL active_revision, append a revision, then advance the pointer atomically.
CREATE TABLE histories (
  id TEXT PRIMARY KEY, work_id TEXT NOT NULL UNIQUE,
  work_kind TEXT NOT NULL DEFAULT 'game' CHECK(work_kind='game'),
  active_revision INTEGER, UNIQUE(id,work_id),
  FOREIGN KEY(work_id,work_kind) REFERENCES works(id,kind),
  FOREIGN KEY(id,active_revision) REFERENCES history_revisions(history_id,revision)
) STRICT;
-- The writer performs full schema, event identity, asset and edition checks before insert.
CREATE TABLE history_revisions (
  history_id TEXT NOT NULL, work_id TEXT NOT NULL,
  revision INTEGER NOT NULL CHECK(revision>0), created_ms INTEGER NOT NULL,
  snapshot_json TEXT NOT NULL CHECK(json_valid(snapshot_json)
    AND json_extract(snapshot_json,'$.schemaVersion') IS 1
    AND json_extract(snapshot_json,'$.id') IS history_id
    AND json_extract(snapshot_json,'$.workId') IS work_id
    AND json_type(snapshot_json,'$.title') IS 'text'
    AND json_type(snapshot_json,'$.introduction') IS 'text'
    AND json_type(snapshot_json,'$.chapters') IS 'array'),
  PRIMARY KEY(history_id,revision),
  FOREIGN KEY(history_id,work_id) REFERENCES histories(id,work_id)
) STRICT;
CREATE TRIGGER revisions_no_update BEFORE UPDATE ON history_revisions
BEGIN SELECT RAISE(ABORT,'immutable history revision'); END;
CREATE TRIGGER revisions_no_delete BEFORE DELETE ON history_revisions
BEGIN SELECT RAISE(ABORT,'immutable history revision'); END;
-- Stable event IDs survive reordering. The writer verifies membership in the source revision.
CREATE TABLE history_progress (
  profile_id TEXT NOT NULL REFERENCES profiles(id), history_id TEXT NOT NULL,
  event_id TEXT NOT NULL, revision INTEGER NOT NULL, last_seen_ms INTEGER NOT NULL,
  PRIMARY KEY(profile_id,history_id,event_id),
  FOREIGN KEY(history_id,revision) REFERENCES history_revisions(history_id,revision)
) STRICT;
CREATE INDEX progress_resume ON history_progress(profile_id,history_id,last_seen_ms DESC,event_id);

-- Theme IDs refer to validated packages on disk. Missing packages fall back to the built-in UI.
CREATE TABLE theme_settings (
  profile_id TEXT PRIMARY KEY REFERENCES profiles(id),
  mode TEXT NOT NULL CHECK(mode IN ('fixed','startup','daily','weekly')),
  fixed_theme_id TEXT, last_theme_id TEXT, period_key TEXT,
  avoid_repeat INTEGER NOT NULL DEFAULT 1 CHECK(avoid_repeat IN (0,1)),
  CHECK(mode<>'fixed' OR fixed_theme_id IS NOT NULL)
) STRICT;
CREATE TABLE theme_pools (
  profile_id TEXT NOT NULL REFERENCES theme_settings(profile_id), theme_id TEXT NOT NULL,
  PRIMARY KEY(profile_id,theme_id)
) STRICT;
-- Append sanitized events in the domain transaction. Retention must never reuse a cursor.
CREATE TABLE outbox (
  seq INTEGER PRIMARY KEY AUTOINCREMENT, topic TEXT NOT NULL,
  profile_id TEXT REFERENCES profiles(id), payload_json TEXT NOT NULL CHECK(json_valid(payload_json)),
  created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX outbox_retention ON outbox(created_ms);
PRAGMA user_version = 1;
COMMIT;
