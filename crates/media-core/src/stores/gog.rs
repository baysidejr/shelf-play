//! Reads the catalog that GOG's own store page uses. It needs no key and no account.

use contracts::{StoreName, StorePrice, StoreShelf};
use serde::Deserialize;

use super::{Found, Money, Shop, Unread, Wanted};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    pages: u32,
    products: Vec<Product>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    id: String,
    title: String,
    /// Such as `2016.02.26`.
    release_date: Option<String>,
    #[serde(default)]
    developers: Vec<String>,
    #[serde(default)]
    publishers: Vec<String>,
    #[serde(default)]
    operating_systems: Vec<String>,
    price: Option<Price>,
    product_state: Option<String>,
    cover_horizontal: Option<String>,
    store_link: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Price {
    #[serde(rename = "final")]
    now: String,
    base: Option<String>,
    /// Such as `-75%`.
    discount: Option<String>,
    final_money: Option<Amount>,
}

#[derive(Debug, Deserialize)]
struct Amount {
    amount: String,
    #[serde(default)]
    currency: String,
}

pub async fn list(shop: &Shop, wanted: &Wanted) -> Result<(Vec<Found>, bool), Unread> {
    let mut query = vec![
        ("limit", wanted.count.to_string()),
        ("page", wanted.page.to_string()),
        ("productType", "in:game,pack".into()),
        ("locale", "en-US".into()),
        ("countryCode", wanted.country.code.into()),
        ("currencyCode", wanted.country.gog_money.into()),
    ];
    let mut add = |name, value: &str| query.push((name, value.to_owned()));
    match wanted.shelf {
        StoreShelf::Popular => add("order", "desc:trending"),
        StoreShelf::Sale => {
            add("order", "desc:trending");
            add("discounted", "eq:true");
        }
        StoreShelf::New => {
            add("order", "desc:storeReleaseDate");
            add("releaseStatuses", "in:new-arrival");
        }
        StoreShelf::Search => {
            add("order", "desc:score");
            add("query", &format!("like:{}", wanted.query));
        }
    }
    let catalog: Catalog = shop.ask(&shop.sites.gog_catalog, &query).await?;
    let more = wanted.page < catalog.pages;
    let games = catalog.products.into_iter();
    let games = games.filter(|one| wanted.fits(&one.title));
    Ok((games.filter_map(|one| game(shop, one)).collect(), more))
}

fn game(shop: &Shop, product: Product) -> Option<Found> {
    // A link from outside never leads anywhere but to the store.
    let page = product.store_link?;
    let is_ours = page.starts_with(&shop.sites.gog_pages);
    let is_number = product.id.bytes().all(|byte| byte.is_ascii_digit());
    if !is_ours || !is_number || product.id.is_empty() {
        return None;
    }
    let is_sold = product.product_state.as_deref() != Some("coming-soon");
    let price = product.price.filter(|_| is_sold);
    // They have no list of demos, only this.
    let is_demo = price.as_ref().is_some_and(is_free) && product.title.ends_with("Demo");
    if is_demo {
        return None;
    }
    let (price, money) = match price {
        Some(price) => priced(price),
        None => (None, None),
    };
    let systems = product
        .operating_systems
        .iter()
        .map(|name| match name.as_str() {
            "osx" => "macos".to_owned(),
            other => other.to_owned(),
        });
    Some(Found {
        store: StoreName::Gog,
        // It has one item for each game, of the same number.
        item: price
            .as_ref()
            .filter(|price| !price.is_free)
            .map(|_| product.id.clone()),
        id: product.id,
        title: product.title,
        art: product
            .cover_horizontal
            .as_deref()
            .map(|address| sized(address, "_product_card_v2_mobile_slider_639.jpg")),
        backdrop: product
            .cover_horizontal
            .as_deref()
            .map(|address| sized(address, "_1600.jpg")),
        summary: None,
        year: product
            .release_date
            .as_deref()
            .and_then(|date| date.get(..4)?.parse().ok()),
        developers: product.developers,
        publishers: product.publishers,
        price,
        money,
        systems: systems.collect(),
        page,
    })
}

fn is_free(price: &Price) -> bool {
    let amount = price
        .final_money
        .as_ref()
        .and_then(|money| money.amount.parse().ok());
    amount == Some(0.0)
}

/// It writes every dollar as `$`. Steam says which one it is, so both have to.
fn signed(price: &str, money: Option<&str>) -> String {
    let sign = match money {
        Some("AUD") => "A$ ",
        Some("CAD") => "C$ ",
        _ => "$",
    };
    let amount = price.strip_prefix('$');
    amount.map_or_else(|| price.to_owned(), |amount| format!("{sign}{amount}"))
}

fn priced(price: Price) -> (Option<StorePrice>, Option<Money>) {
    let percent = price.discount.as_deref().unwrap_or("");
    let percent: u8 = percent.trim_matches(['-', '%']).parse().unwrap_or(0);
    let dollars = price.final_money.as_ref().map(|money| &*money.currency);
    let shown = StorePrice {
        is_free: is_free(&price),
        before: price
            .base
            .as_deref()
            .filter(|_| percent > 0)
            .map(|before| signed(before, dollars)),
        percent_off: percent,
        now: signed(&price.now, dollars),
    };
    let money = price.final_money.and_then(|money| {
        let amount: f64 = money.amount.parse().ok()?;
        Some(Money::new((amount * 100.0).round() as i64, &shown.now))
    });
    (Some(shown), money)
}

/// They make each picture in many sizes: these are 639 by 361, and 1600 by 740.
fn sized(address: &str, size: &str) -> String {
    match address.rsplit_once('.') {
        Some((name, _)) if name.starts_with("http") && !address.ends_with('/') => {
            format!("{name}{size}")
        }
        _ => address.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dollars_say_whose_they_are() {
        let price = |now: &str, money: &str| {
            let price = serde_json::json!({"final": now, "base": now, "discount": "-10%",
                "finalMoney": {"amount": "7.55", "currency": money}});
            priced(serde_json::from_value(price).unwrap())
        };
        let (shown, money) = price("$7.55", "AUD");
        let shown = shown.unwrap();
        assert_eq!(shown.now, "A$ 7.55");
        assert_eq!(shown.before.as_deref(), Some("A$ 7.55"));
        assert_eq!(money, Some(Money::new(755, "A$ 7.55")));
        assert_eq!(price("$7.55", "USD").0.unwrap().now, "$7.55");
        assert_eq!(price("7,55 €", "EUR").0.unwrap().now, "7,55 €");
    }
}
