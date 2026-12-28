-- What the owner joined, with enough to take it apart again.
CREATE TABLE work_merges (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kept_id TEXT NOT NULL,
  absorbed_id TEXT NOT NULL,
  moved_json TEXT NOT NULL CHECK(json_valid(moved_json)),
  created_ms INTEGER NOT NULL,
  undone_ms INTEGER
) STRICT;
-- Pairs with similar names that the owner says are different titles.
CREATE TABLE different_works (
  first_id TEXT NOT NULL,
  second_id TEXT NOT NULL CHECK(first_id < second_id),
  PRIMARY KEY(first_id, second_id)
) STRICT;
