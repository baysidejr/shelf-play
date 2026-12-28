CREATE TABLE profile_settings (
  profile_id TEXT PRIMARY KEY REFERENCES profiles(id),
  settings_json TEXT NOT NULL CHECK(json_valid(settings_json))
) STRICT;
