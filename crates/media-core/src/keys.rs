//! The owner's own keys for services on the internet, in `keys.json`. An empty one counts as missing.
//! They never go into a log, an error, a theme or an answer to the TV app.

use std::collections::HashMap;
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::Path;

/// Windows hides the end of a name, so a new text file can get a second one.
const FILES: [&str; 2] = ["keys.json", "keys.json.txt"];

/// `alone` is a text file that holds just this key.
pub fn key(data: &Path, name: &str, alone: &str) -> Result<Option<String>> {
    for file in FILES {
        if let Some(text) = read(&data.join(file))? {
            // The error of the parser can quote a key.
            let mut keys: HashMap<String, Option<String>> =
                serde_json::from_str(&text).map_err(|error| {
                    let place = format!("line {}, column {}", error.line(), error.column());
                    Error::new(ErrorKind::InvalidData, format!("{file} at {place}"))
                })?;
            if let Some(key) = keys.remove(name).flatten().and_then(filled) {
                return Ok(Some(key));
            }
        }
    }
    for file in [alone.to_owned(), format!("{alone}.txt")] {
        if let Some(key) = read(&data.join(file))?.and_then(filled) {
            return Ok(Some(key));
        }
    }
    Ok(None)
}

fn filled(key: String) -> Option<String> {
    let key = key.trim();
    (!key.is_empty()).then(|| key.to_owned())
}

fn read(file: &Path) -> Result<Option<String>> {
    match fs::read_to_string(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        // Some editors put a mark in front.
        text => Ok(Some(text?.trim_start_matches('\u{feff}').to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_file_holds_all_keys_and_a_file_can_hold_one() {
        let data = std::env::temp_dir().join(format!("shelf-play-keys-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        let write = |name: &str, text: &str| fs::write(data.join(name), text).unwrap();
        let tmdb = || key(&data, "tmdb", "tmdb.txt");
        assert_eq!(tmdb().unwrap(), None);
        write("tmdb.txt.txt", "\u{feff}abc\r\n");
        assert_eq!(tmdb().unwrap(), Some("abc".into()));
        write("tmdb.txt", " \n");
        assert_eq!(tmdb().unwrap(), Some("abc".into()));

        write("keys.json", r#"{"tmdb": "", "another": null}"#);
        assert_eq!(tmdb().unwrap(), Some("abc".into()), "empty is not set");
        write(
            "keys.json",
            "\u{feff}{\"tmdb\": \" def \", \"another\": \"\"}",
        );
        assert_eq!(tmdb().unwrap(), Some("def".into()));
        for broken in [r#"{"tmdb": "secret" "another": ""}"#, r#""secret""#] {
            write("keys.json", broken);
            let error = tmdb().unwrap_err().to_string();
            assert!(
                error.contains("line 1") && !error.contains("secret"),
                "{error}"
            );
        }
        fs::remove_dir_all(data).unwrap();
    }
}
