//! Whether two stores mean the same game. They write titles and names in their own ways.

/// `Ⅱ`, `II` and `2` are the same number.
const NUMBERS: [(&str, &str); 18] = [
    ("ii", "2"),
    ("iii", "3"),
    ("iv", "4"),
    ("v", "5"),
    ("vi", "6"),
    ("vii", "7"),
    ("viii", "8"),
    ("ix", "9"),
    ("x", "10"),
    ("xi", "11"),
    ("xii", "12"),
    ("xiii", "13"),
    ("xiv", "14"),
    ("xv", "15"),
    ("xvi", "16"),
    ("one", "1"),
    ("two", "2"),
    ("three", "3"),
];

/// They say nothing about which company it is.
const COMPANY: [&str; 16] = [
    "ab",
    "bv",
    "co",
    "corp",
    "entertainment",
    "game",
    "games",
    "gmbh",
    "inc",
    "interactive",
    "limited",
    "llc",
    "ltd",
    "sa",
    "studio",
    "studios",
];

fn words(text: &str) -> Vec<String> {
    let text = text
        .replace(['™', '®', '©', '\'', '’'], "")
        .replace('&', " and ");
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn plain(title: &str) -> Vec<String> {
    let number = |word: String| {
        let known = NUMBERS.iter().find(|(name, _)| *name == word);
        known.map_or(word, |(_, number)| (*number).to_owned())
    };
    let mut words: Vec<String> = words(title).into_iter().map(number).collect();
    // One store writes `The Witcher`, and the other `Witcher, The`.
    words.retain(|word| word != "the");
    words
}

/// `DOOM (2016)` without its year, for a game of that year.
pub fn without_year(title: &str, year: Option<i32>) -> &str {
    let ending = year.map(|year| format!("({year})"));
    let short = ending.and_then(|ending| title.trim_end().strip_suffix(&ending));
    short.unwrap_or(title)
}

pub fn same_title(one: &str, other: &str) -> bool {
    let one = plain(one);
    // Spaces differ too, as in `Star Craft`.
    !one.is_empty() && one.concat() == plain(other).concat()
}

/// Signs confuse the search of both stores.
pub fn to_search(title: &str) -> String {
    let text = title.replace(['™', '®', '©'], "");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn same_maker(ones: &[String], others: &[String]) -> bool {
    let name = |text: &String| {
        let all = words(text);
        let own: Vec<_> = all
            .iter()
            .filter(|word| !COMPANY.contains(&word.as_str()))
            .collect();
        if own.is_empty() {
            all.concat()
        } else {
            own.into_iter().map(String::as_str).collect()
        }
    };
    let others: Vec<String> = others.iter().map(name).collect();
    ones.iter()
        .map(name)
        .any(|one| !one.is_empty() && others.contains(&one))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_write_titles_in_their_own_ways() {
        for (one, other) in [
            (
                "Baldur's Gate II: Enhanced Edition",
                "Baldur’s Gate 2 Enhanced Edition",
            ),
            (
                "Heroes of Might & Magic® III",
                "Heroes of Might and Magic 3",
            ),
            ("The Witcher", "Witcher, The"),
            ("Starcraft™", "Star Craft"),
        ] {
            assert!(same_title(one, other), "{one} and {other}");
        }
        for (one, other) in [
            ("Steel Sky", "Steel Sky 2"),
            ("Steel Sky", "Steel Sky: Deluxe Edition"),
            ("™", "®"),
        ] {
            assert!(!same_title(one, other), "{one} and {other}");
        }
        assert_eq!(without_year("Steel Sky (2016)", Some(2016)), "Steel Sky ");
        assert_eq!(
            without_year("Steel Sky (2016)", Some(1994)),
            "Steel Sky (2016)"
        );
        assert_eq!(to_search("Fallout®  4"), "Fallout 4");
    }

    #[test]
    fn companies_are_known_by_their_own_name() {
        let is = |one: &str, other: &str| same_maker(&[one.into()], &["X".into(), other.into()]);
        assert!(is("Revolution Software Ltd.", "Revolution Software"));
        assert!(is("Larian Studios", "Larian Studios Games Ltd"));
        assert!(!is("Harbor Games", "Other Games"));
        assert!(!is("Games Studio", "Studio"));
        assert!(!same_maker(&[], &[]));
    }
}
