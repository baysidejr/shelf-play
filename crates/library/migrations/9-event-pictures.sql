-- The picture that was found for one event of a history. It is only for this computer, so it is no part of the
-- history itself and never leaves with it. No picture means that nobody had one when it was looked for.
CREATE TABLE event_pictures (
  history_id TEXT NOT NULL REFERENCES histories(id) ON DELETE CASCADE,
  event_id TEXT NOT NULL,
  looked_ms INTEGER NOT NULL,
  asset_id TEXT REFERENCES assets(id),
  address TEXT,
  credit TEXT,
  PRIMARY KEY(history_id, event_id),
  UNIQUE(history_id, asset_id),
  CHECK((asset_id IS NULL) = (credit IS NULL) AND (asset_id IS NULL) = (address IS NULL))
) STRICT;
