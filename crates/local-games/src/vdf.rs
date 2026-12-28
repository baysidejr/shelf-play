//! Steam's text format: quoted keys, each with a quoted value or a block in braces.

const DEPTH_LIMIT: usize = 16;

#[derive(Debug, PartialEq, Eq)]
pub enum Node {
    Text(String),
    Block(Vec<(String, Node)>),
}

impl Node {
    /// Steam does not mind about upper and lower case in keys.
    pub fn get(&self, key: &str) -> Option<&Node> {
        let Self::Block(entries) = self else {
            return None;
        };
        entries
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, node)| node)
    }

    pub fn children(&self) -> impl Iterator<Item = &Node> {
        let entries = match self {
            Self::Block(entries) => entries.as_slice(),
            Self::Text(_) => &[],
        };
        entries.iter().map(|(_, node)| node)
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Block(_) => None,
        }
    }
}

/// `None` for a file that is cut off or malformed.
pub fn parse(text: &str) -> Option<Node> {
    let mut rest = text.trim_start_matches('\u{feff}');
    let entries = block(&mut rest, 0)?;
    Some(Node::Block(entries))
}

enum Token {
    Text(String),
    Open,
    Close,
    End,
}

fn block(rest: &mut &str, depth: usize) -> Option<Vec<(String, Node)>> {
    let mut entries = Vec::new();
    loop {
        let key = match token(rest)? {
            Token::Text(key) => key,
            Token::Close if depth > 0 => return Some(entries),
            Token::End if depth == 0 => return Some(entries),
            _ => return None,
        };
        let node = match token(rest)? {
            Token::Text(text) => Node::Text(text),
            Token::Open if depth < DEPTH_LIMIT => Node::Block(block(rest, depth + 1)?),
            _ => return None,
        };
        entries.push((key, node));
    }
}

fn token(rest: &mut &str) -> Option<Token> {
    loop {
        *rest = rest.trim_start();
        let Some(comment) = rest.strip_prefix("//") else {
            break;
        };
        *rest = comment.split_once('\n').map_or("", |(_, after)| after);
    }
    let mut letters = rest.chars();
    let token = match letters.next() {
        None => Token::End,
        Some('{') => Token::Open,
        Some('}') => Token::Close,
        Some('"') => {
            let mut text = String::new();
            loop {
                match letters.next()? {
                    '"' => break,
                    '\\' => text.push(match letters.next()? {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    }),
                    other => text.push(other),
                }
            }
            Token::Text(text)
        }
        Some(_) => return None,
    };
    *rest = letters.as_str();
    Some(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_escapes_comments_and_blocks() {
        let text = "\"A\" // note\n{ \"path\" \"D:\\\\Games \\\"x\\\"\" \"empty\" {} }";
        let file = parse(text).unwrap();
        let block = file.get("a").unwrap();
        assert_eq!(block.get("PATH").unwrap().text(), Some("D:\\Games \"x\""));
        assert_eq!(block.get("empty").unwrap().children().count(), 0);
    }

    #[test]
    fn a_file_that_is_cut_off_or_malformed_is_refused() {
        let deep = "\"a\" {".repeat(1000);
        for bad in [
            "\"a\"",
            "\"a\" {",
            "\"a\" \"b",
            "}",
            "\"a\" }",
            "a b",
            &deep,
        ] {
            assert_eq!(parse(bad), None, "{bad:.20}");
        }
    }
}
