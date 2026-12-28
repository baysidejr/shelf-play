-- Titles that the owner does not want on the shelves. Their histories and progress stay.
ALTER TABLE works ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0 CHECK(hidden IN (0, 1));
