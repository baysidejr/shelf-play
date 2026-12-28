-- The epoch names one life of this database. A restore starts a new one, because sequence numbers
-- that were already handed out can come back with other events behind them.
CREATE TABLE library_state (
  only_row INTEGER PRIMARY KEY CHECK(only_row = 1),
  epoch TEXT NOT NULL
) STRICT;
INSERT INTO library_state VALUES (1, lower(hex(randomblob(16))));
