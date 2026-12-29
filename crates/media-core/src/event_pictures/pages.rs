//! The picture that a page names for links to it, which is what other sites and messengers show, too.
//! See <https://ogp.me>.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE};
use reqwest::{Client, Url, redirect::Policy};

use super::{ANSWER, LARGEST, Offer, Reach};

/// It stands at the start of a page.
const START: usize = 1024 * 1024;
const HOPS: usize = 5;
/// The sign or an advert of a site instead of a picture for the page.
const SIGNS: [&str; 9] = [
    "logo",
    "default",
    "placeholder",
    "avatar",
    "favicon",
    "icon",
    "generic",
    "social",
    "banner",
];

pub struct Pages {
    client: Client,
    reach: Reach,
    /// Whether anybody answered since the start, or there was nobody to ask.
    heard: AtomicBool,
}

impl Pages {
    pub fn has_heard(&self) -> bool {
        self.heard.load(Relaxed)
    }

    pub fn new(reach: Reach) -> reqwest::Result<Self> {
        let limits = reach.clone();
        let redirects = Policy::custom(move |hop| {
            if hop.previous().len() > HOPS || !is_allowed(&limits, hop.url()) {
                hop.stop()
            } else {
                hop.follow()
            }
        });
        let mut client = Client::builder().timeout(ANSWER).redirect(redirects);
        if reach == Reach::Public {
            // A proxy would look up the names instead, and could reach the owner's network.
            client = client.no_proxy().https_only(true);
            client = client.dns_resolver(Arc::new(PublicOnly));
        }
        Ok(Self {
            client: client.user_agent("media-center").build()?,
            heard: AtomicBool::new(reach == Reach::Nowhere),
            reach,
        })
    }

    /// The page to read for a source. `None` for one that is not to be read. The stores' pages of a game only
    /// have the cover.
    pub fn address(&self, source: &str) -> Option<Url> {
        let mut page = Url::parse(source).ok()?;
        page.set_fragment(None);
        let host = page.host_str()?.trim_start_matches("www.");
        let is_store = host == "store.steampowered.com"
            || host == "gog.com" && page.path().split('/').any(|part| part == "game");
        // Every thread of a forum has the same picture, and it is about the forum.
        let is_forum = host.split('.').chain(page.path().split('/'));
        let is_forum = is_forum
            .into_iter()
            .any(|part| ["forum", "forums"].contains(&part));
        (!is_store && !is_forum && is_allowed(&self.reach, &page)).then_some(page)
    }

    /// A page that does not answer has no picture either. Many turn programs away.
    pub async fn picture_of(&self, page: &Url) -> Option<Offer> {
        let (last, start) = self.read(page.clone(), START, true).await?;
        let picture = last.join(&named(&String::from_utf8_lossy(&start))?).ok()?;
        if is_sign(&picture) || !is_allowed(&self.reach, &picture) {
            return None;
        }
        let host = page.host_str()?.trim_start_matches("www.");
        Some(Offer {
            address: picture.into(),
            credit: format!("Picture: {host}"),
            is_from_store: false,
        })
    }

    pub async fn picture(&self, address: Url) -> Option<Vec<u8>> {
        let picture = self.read(address, LARGEST, false).await?;
        Some(picture.1)
    }

    /// Up to `largest` bytes, and the address that they came from in the end. A longer answer is cut or refused.
    async fn read(&self, address: Url, largest: usize, cut: bool) -> Option<(Url, Vec<u8>)> {
        if !is_allowed(&self.reach, &address) {
            return None;
        }
        let address = match &self.reach {
            Reach::StandIn(site) => Url::parse(site).ok()?.join(address.path()).ok()?,
            _ => address,
        };
        let wanted = if cut {
            "text/html"
        } else {
            "image/webp,image/png,image/jpeg"
        };
        let mut answer = self
            .client
            .get(address)
            .header(ACCEPT, wanted)
            .header(ACCEPT_LANGUAGE, "en")
            .send()
            .await
            .ok()?;
        self.heard.store(true, Relaxed);
        if !answer.status().is_success() {
            return None;
        }
        let last = answer.url().clone();
        let mut bytes = Vec::new();
        while let Some(part) = answer.chunk().await.ok()? {
            bytes.extend_from_slice(&part);
            if bytes.len() > largest {
                return cut.then_some((last, bytes));
            }
        }
        Some((last, bytes))
    }
}

/// Whether the name of a picture says that it stands for a whole site.
fn is_sign(picture: &Url) -> bool {
    let file = picture.path().to_lowercase();
    SIGNS.iter().any(|sign| file.contains(sign))
}

fn is_allowed(reach: &Reach, address: &Url) -> bool {
    match reach {
        Reach::Nowhere => false,
        Reach::StandIn(_) => true,
        Reach::Public => {
            let has_name = address.domain().is_some_and(|name| name.contains('.'));
            address.scheme() == "https"
                && address.port().is_none()
                && address.username().is_empty()
                && has_name
        }
    }
}

/// Looks up names, and knows no computer that isn't on the public internet.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let found: Vec<SocketAddr> = found.filter(|one| is_public(one.ip())).collect();
            if found.is_empty() {
                return Err("no public address has this name".into());
            }
            let found: Addrs = Box::new(found.into_iter());
            Ok(found)
        })
    }
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            let [first, second, third, _] = address.octets();
            !(address.is_private()
                || address.is_loopback()
                || address.is_link_local()
                || address.is_documentation()
                || first == 0
                || first >= 224
                || (first == 100 && (64..128).contains(&second))
                || (first == 192 && second == 0 && third == 0)
                || (first == 198 && (18..20).contains(&second)))
        }
        IpAddr::V6(address) => {
            // Everything public begins with 2000::/3. Some of it leads to IPv4 addresses or nowhere.
            let [first, second, ..] = address.segments();
            (0x2000..0x4000).contains(&first)
                && first != 0x2002
                && !(first == 0x2001 && (second < 0x200 || second == 0xDB8))
        }
    }
}

/// The address of the picture that the head of a page names.
fn named(page: &str) -> Option<String> {
    let mut found: Option<(usize, String)> = None;
    for (start, _) in page.match_indices("<meta") {
        let tag = &page[start + 5..];
        let mut name = None;
        let mut content = None;
        for (key, value) in attributes(tag) {
            match key.to_ascii_lowercase().as_str() {
                "property" | "name" => name = Some(value),
                "content" => content = Some(value),
                _ => {}
            }
        }
        let known = [
            "og:image:secure_url",
            "og:image",
            "og:image:url",
            "twitter:image",
        ];
        let rank = known.iter().position(|known| name == Some(known));
        let (Some(rank), Some(content)) = (rank, content) else {
            continue;
        };
        let is_better = found.as_ref().is_none_or(|(best, _)| rank < *best);
        if is_better && !content.trim().is_empty() {
            let content = content.trim().replace("&#x2F;", "/").replace("&amp;", "&");
            found = Some((rank, content));
        }
    }
    found.map(|(_, address)| address)
}

/// The names and values of a tag, from after its name to its end.
fn attributes(tag: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = tag;
    std::iter::from_fn(move || {
        loop {
            rest = rest.trim_start_matches(|sign: char| sign.is_whitespace() || sign == '/');
            if rest.is_empty() || rest.starts_with('>') {
                return None;
            }
            let end = rest.find(|sign: char| sign.is_whitespace() || "=>/".contains(sign));
            let end = end.unwrap_or(rest.len());
            let key = &rest[..end];
            rest = rest[end..].trim_start();
            let Some(value) = rest.strip_prefix('=') else {
                if end == 0 {
                    return None;
                }
                continue;
            };
            let value = value.trim_start();
            let quote = value.chars().next().filter(|sign| "\"'".contains(*sign));
            let (value, after) = match quote {
                Some(quote) => value[1..].split_once(quote)?,
                None => {
                    let end = value.find(|sign: char| sign.is_whitespace() || sign == '>');
                    value.split_at(end.unwrap_or(value.len()))
                }
            };
            rest = after;
            return Some((key, value));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_names_its_picture() {
        let page = "<html><head><meta charset=utf-8><META x><meta name='twitter:image' content='/small.jpg'>
            <meta data-x content=\"https://a.example/x.jpg?a=1&amp;b=2\" property=\"og:image\"/>
            <meta property=og:image content=https://a.example/second.jpg>";
        assert_eq!(named(page).unwrap(), "https://a.example/x.jpg?a=1&b=2");
        assert_eq!(named("<meta property=og:image content='"), None);
        assert_eq!(
            named("<meta =a><meta property=\"og:image\" content=\" \">"),
            None
        );
        assert_eq!(
            named("<meta name=twitter:image content=/a.png>").unwrap(),
            "/a.png"
        );
    }

    #[test]
    fn only_public_pages_are_read() {
        let pages = Pages::new(Reach::Public).unwrap();
        let reads = |address: &str| pages.address(address).map(String::from);
        let page = Some("https://www.news.example/a?b=1".to_owned());
        assert_eq!(reads("https://www.news.example/a?b=1#c"), page);
        for bad in [
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://2130706433/",
            "https://router/",
            "https://news.example:8443/",
            "https://me@news.example/",
            "http://news.example/",
            "ftp://news.example/",
            "file:///etc/passwd",
            "https://store.steampowered.com/app/20/",
            "https://www.gog.com/en/game/lantern",
            "https://forums.news.example/302652/lantern",
            "https://www.news.example/forum/showthread.php?t=1",
            "not an address",
        ] {
            assert_eq!(reads(bad), None, "{bad}");
        }
        assert!(reads("https://www.gog.com/news/lantern").is_some());
        for (address, public) in [
            ("93.184.215.14", true),
            ("10.0.0.1", false),
            ("192.168.1.1", false),
            ("172.20.0.1", false),
            ("169.254.169.254", false),
            ("100.100.0.1", false),
            ("0.0.0.0", false),
            ("239.0.0.1", false),
            ("2606:2800:21f::1", true),
            ("::1", false),
            ("::ffff:10.0.0.1", false),
            ("fe80::1", false),
            ("fd00::1", false),
            ("2002:a00:1::", false),
            ("2001:0:a00:1::", false),
        ] {
            assert_eq!(is_public(address.parse().unwrap()), public, "{address}");
        }
    }
}
