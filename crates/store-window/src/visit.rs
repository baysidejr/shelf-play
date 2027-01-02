//! What one visit to a store is for, and which addresses it may open.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Gog,
    Steam,
}

impl Store {
    pub fn name(self) -> &'static str {
        match self {
            Self::Gog => "GOG",
            Self::Steam => "Steam",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Gog => "gog",
            Self::Steam => "steam",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    pub store: Store,
    /// The page of a game. Without one, the cart opens.
    pub page: Option<String>,
    pub cart: String,
    /// What goes into the cart: the number of the game at GOG, or of the package at Steam.
    pub item: Option<u64>,
    /// Where the sign-in and the cart are kept, like in any browser.
    pub profile: PathBuf,
    /// The window closes at an address that starts like this, and says which one it was. Only a store's sign-in
    /// has one, and nothing of that page is shown.
    pub until: Option<String>,
    /// Says which games the account has, as soon as somebody is signed in, and closes. This address renews an old
    /// sign-in. Only for Steam.
    pub games: Option<String>,
    /// Shows nothing, for somebody who signed in before.
    pub is_hidden: bool,
    /// Reads the names of buttons from the standard input, for tests.
    pub reads_input: bool,
}

const USAGE: &str = "Usage: store-window --store gog|steam --cart <address> --profile <directory> \
    [--page <address> [--item <number>]] [--until <address>] \
    [--games <address> [--hidden]] [--read-input]";

impl Visit {
    pub fn read(mut arguments: impl Iterator<Item = String>) -> Result<Self, &'static str> {
        let (mut store, mut page, mut cart, mut item) = (None, None, None, None);
        let (mut profile, mut until, mut games) = (None, None, None);
        let (mut reads_input, mut is_hidden) = (false, false);
        while let Some(name) = arguments.next() {
            if name == "--read-input" {
                reads_input = true;
                continue;
            }
            if name == "--hidden" {
                is_hidden = true;
                continue;
            }
            let value = arguments.next().ok_or(USAGE)?;
            match name.as_str() {
                "--store" if value == "gog" => store = Some(Store::Gog),
                "--store" if value == "steam" => store = Some(Store::Steam),
                "--page" if may_open(&value) => page = Some(value),
                "--cart" if may_open(&value) => cart = Some(value),
                "--until" if may_open(&value) => until = Some(value),
                "--games" if may_open(&value) => games = Some(value),
                "--item" => item = Some(value.parse().map_err(|_| USAGE)?),
                "--profile" => profile = Some(value.into()),
                _ => return Err(USAGE),
            }
        }
        Ok(Self {
            store: store.ok_or(USAGE)?,
            page,
            cart: cart.ok_or(USAGE)?,
            item,
            profile: profile.ok_or(USAGE)?,
            until,
            games,
            is_hidden,
            reads_input,
        })
    }

    /// Presses the store's button for the cart. Only a number of ours gets into the script.
    pub fn script(&self) -> Option<String> {
        let item = self.item?;
        self.page.as_ref()?;
        Some(
            include_str!("add.js")
                .replacen("= STORE;", &format!("= '{}';", self.store.id()), 1)
                .replacen("= ITEM;", &format!("= {item};"), 1),
        )
    }

    /// Asks a page of Steam for the games of the account. `word` tells its answer from what a page says.
    pub fn games_script(&self, address: &str, word: &str) -> Option<String> {
        let renew = self.games.as_ref()?;
        // Only Steam's own pages are asked, and no other page gets the word.
        if origin(address) != origin(&self.cart) {
            return None;
        }
        Some(
            include_str!("games.js")
                .replacen("= QUIET;", &format!("= {};", self.is_hidden), 1)
                .replacen("= RENEW;", &format!("= {};", serde_json::json!(renew)), 1)
                .replace("WORD", word),
        )
    }

    /// Whether this is still the page of the game. The store can add to its address.
    pub fn is_page(&self, address: &str) -> bool {
        let Some(page) = self.page.as_deref().map(plain) else {
            return false;
        };
        let address = plain(address);
        address == page || address.starts_with(&format!("{page}/"))
    }

    pub fn is_cart(&self, address: &str) -> bool {
        plain(address) == plain(&self.cart)
    }
}

/// An address without what follows its path.
fn plain(address: &str) -> String {
    let end = address.find(['?', '#']).unwrap_or(address.len());
    address[..end].trim_end_matches('/').to_owned()
}

/// Banks and payment services have addresses of their own, so every safe one may open. Programs, files and
/// other apps may not. A computer's own addresses are for tests.
pub fn may_open(address: &str) -> bool {
    address.starts_with("https://")
        || address == "about:blank"
        || address == "about:srcdoc"
        || address.starts_with("blob:https://")
        || address.starts_with("http://127.0.0.1:")
}

fn origin(address: &str) -> (bool, &str) {
    (address.starts_with("https://"), host(address))
}

/// The part that says whose page it is.
pub fn host(address: &str) -> &str {
    let Some((_, rest)) = address.split_once("://") else {
        return "";
    };
    let whole = rest.split(['/', '?', '#']).next().unwrap_or("");
    whole.rsplit('@').next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Visit, &'static str> {
        Visit::read(line.split(' ').map(str::to_owned))
    }

    const GAME: &str = "--store steam --page https://store.steampowered.com/app/12 --item 34 \
        --cart https://store.steampowered.com/cart/ --profile here";

    #[test]
    fn a_visit_needs_a_store_and_safe_addresses() {
        let visit = read(GAME).unwrap();
        assert_eq!(visit.store, Store::Steam);
        assert!(visit.script().unwrap().contains("const item = 34;"));
        assert!(visit.script().unwrap().contains("const store = 'steam';"));
        assert!(read("--store steam --profile here").is_err());
        assert!(
            read(&GAME.replace("https://store.steampowered.com/app/12", "file:///etc")).is_err()
        );
        assert!(read(&GAME.replace("34", "34;alert(1)")).is_err());
        let cart = read("--store gog --cart https://www.gog.com/en/checkout --profile here");
        let cart = cart.unwrap();
        assert_eq!(cart.script(), None);
        assert!(cart.is_cart("https://www.gog.com/en/checkout/?from=game"));
        assert!(!cart.is_cart("https://www.gog.com/en/checkout/payment"));
    }

    #[test]
    fn only_steam_is_asked_for_the_games() {
        let line = "--store steam --cart https://store.steampowered.com/login/ --profile here \
            --games https://login.steampowered.com/jwt/ajaxrefresh --hidden";
        let visit = read(line).unwrap();
        let script = visit.games_script("https://store.steampowered.com/about/", "ab12");
        let script = script.unwrap();
        assert!(script.contains("const quiet = true;") && script.contains("'ab12'"));
        assert!(
            script.contains("const renew = \"https://login.steampowered.com/jwt/ajaxrefresh\";")
        );
        for other in [
            "https://steamcommunity.com/",
            "http://store.steampowered.com/",
            "https://store.steampowered.com@evil.example/",
        ] {
            assert_eq!(visit.games_script(other, "ab12"), None, "{other}");
        }
        let game = read(GAME).unwrap();
        assert_eq!(
            game.games_script("https://store.steampowered.com/", "ab12"),
            None
        );
    }

    #[test]
    fn only_safe_addresses_open() {
        for good in [
            "https://bank.example/3ds",
            "about:blank",
            "http://127.0.0.1:80/",
        ] {
            assert!(may_open(good), "{good}");
        }
        for bad in [
            "http://www.gog.com/",
            "steam://run/12",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "goggalaxy://x",
            "http://127.0.0.1.example/",
        ] {
            assert!(!may_open(bad), "{bad}");
        }
    }

    #[test]
    fn the_host_is_the_one_that_answers() {
        assert_eq!(host("https://www.gog.com/en/checkout"), "www.gog.com");
        assert_eq!(host("https://www.gog.com@evil.example/x"), "evil.example");
        assert_eq!(host("about:blank"), "");
    }

    #[test]
    fn the_store_may_add_to_the_address_of_a_game() {
        let visit = read(GAME).unwrap();
        assert!(visit.is_page("https://store.steampowered.com/app/12/Steel_Sky/?snr=1"));
        assert!(!visit.is_page("https://store.steampowered.com/app/123/"));
        assert!(!visit.is_page("https://store.steampowered.com/agecheck/app/12/"));
    }
}
