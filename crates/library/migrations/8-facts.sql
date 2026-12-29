-- What a store or a collection of facts said about one copy. No facts means that it knew nothing. They belong
-- to the copy, so they follow it when the owner joins two titles or takes them apart.
CREATE TABLE source_facts (
  source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  origin TEXT NOT NULL,
  asked_ms INTEGER NOT NULL,
  facts_json TEXT CHECK(facts_json IS NULL OR json_valid(facts_json)),
  PRIMARY KEY(source_id, origin)
) STRICT;
