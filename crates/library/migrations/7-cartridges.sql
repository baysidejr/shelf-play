-- What the owner approved on a cartridge: which game, and the exact program that starts it.
CREATE TABLE cartridge_payloads (
  cartridge_id TEXT PRIMARY KEY REFERENCES trusted_cartridges(id),
  source_id TEXT NOT NULL REFERENCES sources(id),
  payload_json TEXT NOT NULL CHECK(json_valid(payload_json)),
  identity TEXT NOT NULL
) STRICT;
