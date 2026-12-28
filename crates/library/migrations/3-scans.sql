ALTER TABLE works ADD COLUMN summary TEXT;
-- Browsing games and movies together needs its own order.
CREATE INDEX works_order ON works(sort_title, id);
-- Rises with every change to what the shelves show, so that a page can tell it is out of date.
ALTER TABLE library_state ADD COLUMN generation INTEGER NOT NULL DEFAULT 0;
-- `scan` is the newest scan of a root, or the moment the root went away. Older results are refused.
CREATE TABLE scan_roots (
  root_ref TEXT PRIMARY KEY,
  scan INTEGER NOT NULL
) STRICT;
CREATE INDEX installations_root ON installations(root_ref);
CREATE INDEX sources_provider ON sources(provider, work_id);
CREATE INDEX installations_available ON installations(source_id) WHERE available = 1;
