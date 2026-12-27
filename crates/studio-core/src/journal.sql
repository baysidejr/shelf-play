CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('theme', 'history')),
    head INTEGER NOT NULL
) STRICT;

-- A revision never changes. Undo and redo add a new one with an older document.
CREATE TABLE IF NOT EXISTS revisions (
    project_id TEXT NOT NULL REFERENCES projects (id),
    revision INTEGER NOT NULL CHECK (revision >= 0),
    digest TEXT NOT NULL,
    document TEXT NOT NULL,
    -- The revisions whose documents the next undo and redo bring back.
    undo_to INTEGER,
    redo_to INTEGER,
    PRIMARY KEY (project_id, revision)
) STRICT;

CREATE TABLE IF NOT EXISTS operations (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id TEXT NOT NULL REFERENCES projects (id),
    operation_id TEXT NOT NULL,
    caller TEXT NOT NULL,
    tool TEXT NOT NULL,
    request TEXT NOT NULL,
    parent INTEGER,
    revision INTEGER NOT NULL,
    changed_ids TEXT NOT NULL,
    result TEXT NOT NULL,
    created_ms INTEGER NOT NULL,
    UNIQUE (project_id, operation_id),
    FOREIGN KEY (project_id, revision) REFERENCES revisions (project_id, revision)
) STRICT;

CREATE TRIGGER IF NOT EXISTS revisions_are_final BEFORE UPDATE ON revisions
BEGIN SELECT RAISE(ABORT, 'revisions are immutable'); END;
CREATE TRIGGER IF NOT EXISTS revisions_are_kept BEFORE DELETE ON revisions
BEGIN SELECT RAISE(ABORT, 'revisions are immutable'); END;
