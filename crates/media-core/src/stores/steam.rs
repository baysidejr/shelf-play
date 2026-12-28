//! Reads the lists of Steam's store page, and then the details of all those games at once. Neither needs a
//! key or an account.

use contracts::{StoreName, StorePrice, StoreShelf};
use serde::Deserialize;
use serde_json::json;

use super::{Found, Money, Shop, Unread, Wanted, year_of};

#[derive(Debug, Deserialize)]
struct List {
    #[serde(default)]
    items: Vec<Listed>,
}

#[derive(Debug, Deserialize)]
struct Listed {
    #[serde(default)]
    name: String,
    /// The only place with the number of the game: `…/apps/413150/…`.
    logo: String,
}

#[derive(Debug, Deserialize)]
struct Answer {
    response: Items,
}

#[derive(Debug, Default, Deserialize)]
struct Items {
    #[serde(default)]
    store_items: Vec<Item>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Item {
    appid: u32,
    name: String,
    visible: bool,
    is_free: bool,
    is_coming_soon: bool,
    basic_info: Info,
    best_purchase_option: Option<Purchase>,
    purchase_options: Vec<Purchase>,
    release: Release,
    platforms: Platforms,
    assets: Assets,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Info {
    short_description: String,
    developers: Vec<Named>,
    publishers: Vec<Named>,
}

#[derive(Debug, Default, Deserialize)]
struct Named {
    name: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Purchase {
    packageid: Option<u64>,
    /// Cents, as text.
    final_price_in_cents: Option<String>,
    formatted_final_price: Option<String>,
    formatted_original_price: Option<String>,
    discount_pct: Option<u8>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Release {
    /// In seconds since 1970.
    steam_release_date: Option<i64>,
    original_release_date: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Platforms {
    windows: bool,
    mac: bool,
    steamos_linux: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Assets {
    /// Such as `steam/apps/413150/${FILENAME}?t=1`.
    asset_url_format: String,
    main_capsule: Option<String>,
    header: Option<String>,
    library_hero: Option<String>,
}

/// How many games one page of its lists has.
const PAGE: u32 = 25;

pub async fn list(shop: &Shop, wanted: &Wanted) -> Result<(Vec<Found>, bool), Unread> {
    let mut query = vec![
        ("query", String::new()),
        // Games only.
        ("category1", "998".into()),
        ("json", "1".into()),
        ("cc", wanted.country.code.into()),
        ("l", "english".into()),
    ];
    let mut add = |name, value: &str| query.push((name, value.to_owned()));
    match wanted.shelf {
        StoreShelf::Popular => add("filter", "topsellers"),
        StoreShelf::Sale => {
            add("filter", "topsellers");
            add("specials", "1");
        }
        StoreShelf::New => {
            add("filter", "popularnew");
            add("sort_by", "Released_DESC");
        }
        StoreShelf::Search => add("term", &wanted.query),
    }
    let start = (wanted.page - 1) * wanted.count;
    let end = start + wanted.count;
    let mut items = Vec::new();
    // Its pages have a length of their own, so ours can begin in one and end in the next.
    for page in start / PAGE..=(end - 1) / PAGE {
        let mut query = query.clone();
        query.push(("page", (page + 1).to_string()));
        let list: List = shop.ask(&shop.sites.steam_lists, &query).await?;
        let is_last = list.items.len() < PAGE as usize;
        let numbered = (page * PAGE..).zip(list.items);
        items.extend(numbered.filter(|(place, _)| (start..end).contains(place)));
        if is_last {
            break;
        }
    }
    let more = items.len() >= wanted.count as usize;
    let mut apps: Vec<u32> = Vec::new();
    for (_, listed) in &items {
        let app = app(&listed.logo).filter(|app| !apps.contains(app));
        if let Some(app) = app.filter(|_| wanted.fits(&listed.name)) {
            apps.push(app);
        }
    }
    Ok((details(shop, wanted, &apps).await?, more))
}

fn app(logo: &str) -> Option<u32> {
    let (_, rest) = logo.split_once("/apps/")?;
    rest.split('/').next()?.parse().ok()
}

async fn details(shop: &Shop, wanted: &Wanted, apps: &[u32]) -> Result<Vec<Found>, Unread> {
    if apps.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<_> = apps.iter().map(|app| json!({ "appid": app })).collect();
    let input = json!({
        "ids": ids,
        "context": {"language": "english", "country_code": wanted.country.code},
        "data_request": {"include_basic_info": true, "include_release": true,
            "include_platforms": true, "include_assets": true,
            "include_all_purchase_options": true},
    });
    let query = [("input_json", input.to_string())];
    let answer: Answer = shop.ask(&shop.sites.steam_details, &query).await?;
    let items = answer.response.store_items;
    // The order of the list counts.
    let games = apps
        .iter()
        .filter_map(|app| items.iter().find(|item| item.appid == *app));
    Ok(games
        .filter(|item| item.visible)
        .map(|item| game(shop, item))
        .collect())
}

/// What Steam calls the best can be a bundle with other games. The price has to be the one of this game.
fn purchase(item: &Item) -> Option<&Purchase> {
    let best = item.best_purchase_option.as_ref();
    let alone = item
        .purchase_options
        .iter()
        .filter(|one| one.packageid.is_some())
        .min_by_key(|one| {
            let cents = one.final_price_in_cents.as_deref();
            cents
                .and_then(|cents| cents.parse().ok())
                .unwrap_or(i64::MAX)
        });
    best.filter(|best| best.packageid.is_some())
        .or(alone)
        .or(best)
}

fn game(shop: &Shop, item: &Item) -> Found {
    let is_sold = !item.is_coming_soon;
    let bought = purchase(item).filter(|_| is_sold);
    let (price, money) = match bought {
        _ if item.is_free && is_sold => (Some(free()), None),
        Some(purchase) => priced(purchase),
        None => (None, None),
    };
    let platforms = [
        (item.platforms.windows, "windows"),
        (item.platforms.mac, "macos"),
        (item.platforms.steamos_linux, "linux"),
    ];
    let names = |list: &[Named]| list.iter().map(|one| one.name.clone()).collect();
    let picture = |file: &Option<String>| {
        let place = &item.assets.asset_url_format;
        let place = place.replace("${FILENAME}", file.as_ref()?);
        Some(format!("{}{place}", shop.sites.steam_pictures))
    };
    let date = item
        .release
        .original_release_date
        // Some games have the number, and nothing in it.
        .filter(|date| *date != 0)
        .or(item.release.steam_release_date);
    let summary = item.basic_info.short_description.trim();
    Found {
        store: StoreName::Steam,
        id: item.appid.to_string(),
        item: bought
            .filter(|_| price.as_ref().is_some_and(|price| !price.is_free))
            .and_then(|purchase| Some(purchase.packageid?.to_string())),
        title: item.name.clone(),
        art: picture(&item.assets.main_capsule).or_else(|| picture(&item.assets.header)),
        backdrop: picture(&item.assets.library_hero),
        summary: (!summary.is_empty()).then(|| summary.to_owned()),
        year: date.filter(|_| is_sold).map(year_of),
        developers: names(&item.basic_info.developers),
        publishers: names(&item.basic_info.publishers),
        price,
        money,
        systems: platforms
            .into_iter()
            .filter(|(there, _)| *there)
            .map(|(_, name)| name.to_owned())
            .collect(),
        page: format!("{}/app/{}/", shop.sites.steam_pages, item.appid),
    }
}

fn free() -> StorePrice {
    StorePrice {
        now: "Free".into(),
        before: None,
        percent_off: 0,
        is_free: true,
    }
}

fn priced(purchase: &Purchase) -> (Option<StorePrice>, Option<Money>) {
    let Some(now) = &purchase.formatted_final_price else {
        return (None, None);
    };
    let percent = purchase.discount_pct.unwrap_or(0);
    let price = StorePrice {
        now: now.clone(),
        before: purchase
            .formatted_original_price
            .clone()
            .filter(|_| percent > 0),
        percent_off: percent,
        is_free: false,
    };
    let cents = purchase.final_price_in_cents.as_ref();
    let cents = cents.and_then(|cents| cents.parse().ok());
    let money = cents.map(|cents| Money::new(cents, now));
    (Some(price), money)
}
