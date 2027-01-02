-- 1 while an account at the store has the game, and 0 once it does not any more. NULL for a copy that no
-- account was asked about.
ALTER TABLE sources ADD COLUMN owned INTEGER CHECK (owned IN (0, 1));
