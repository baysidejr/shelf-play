//! Reads Steam's answer about the games of an account. It is a message of protocol buffers, `service_player.proto`:
//! <https://github.com/SteamDatabase/Protobufs/blob/master/webui/service_player.proto>.

use serde::Serialize;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Game {
    pub id: String,
    pub title: String,
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// `None` for an answer that is cut off, or that is none.
pub fn read(mut message: &[u8]) -> Option<Vec<Game>> {
    let (mut count, mut games, mut listed) = (None, Vec::new(), 0);
    while !message.is_empty() {
        match field(&mut message)? {
            (1, Value::Number(number)) => count = Some(number),
            (2, Value::Bytes(bytes)) => {
                listed += 1;
                games.extend(game(bytes)?);
            }
            _ => {}
        }
    }
    // Without the count, Steam did not tell. That is not the same as an account without games.
    (count? == listed).then_some(games)
}

/// `Some(None)` for a game without a title, which nobody could find on a shelf.
fn game(mut message: &[u8]) -> Option<Option<Game>> {
    let (mut id, mut title) = (0, String::new());
    while !message.is_empty() {
        match field(&mut message)? {
            (1, Value::Number(number)) => id = number,
            (2, Value::Bytes(bytes)) => title = String::from_utf8_lossy(bytes).trim().to_owned(),
            _ => {}
        }
    }
    let is_one = id > 0 && !title.is_empty();
    Some(is_one.then(|| Game {
        id: id.to_string(),
        title,
    }))
}

fn field<'a>(rest: &mut &'a [u8]) -> Option<(u64, Value<'a>)> {
    let key = number(rest)?;
    let value = match key & 7 {
        0 => Value::Number(number(rest)?),
        1 => Value::Bytes(take(rest, 8)?),
        2 => {
            let length = usize::try_from(number(rest)?).ok()?;
            Value::Bytes(take(rest, length)?)
        }
        5 => Value::Bytes(take(rest, 4)?),
        _ => return None,
    };
    Some((key >> 3, value))
}

fn number(rest: &mut &[u8]) -> Option<u64> {
    let mut number = 0;
    for place in 0..10 {
        let byte = take(rest, 1)?[0];
        number |= u64::from(byte & 127) << (7 * place);
        if byte < 128 {
            return Some(number);
        }
    }
    None
}

fn take<'a>(rest: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (taken, after) = rest.split_at_checked(count)?;
    *rest = after;
    Some(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two games: 10 with the title "Tide" and ten minutes of playing, and 300 without a title.
    const ANSWER: &[u8] = b"\x08\x02\x12\x0a\x08\x0a\x12\x04Tide\x20\x0a\x12\x03\x08\xac\x02";

    #[test]
    fn the_games_of_an_account_are_read() {
        let tide = Game {
            id: "10".into(),
            title: "Tide".into(),
        };
        assert_eq!(read(ANSWER), Some(vec![tide]));
        assert_eq!(read(b"\x08\x00"), Some(Vec::new()));
    }

    #[test]
    fn an_answer_that_is_not_whole_says_nothing() {
        assert_eq!(read(b""), None);
        for end in 1..ANSWER.len() {
            assert_eq!(read(&ANSWER[..end]), None, "{end}");
        }
        assert_eq!(read(&[0xff; 30]), None);
    }
}
