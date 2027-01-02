use axum::extract::Query;
use axum::http::header;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;
use crate::log::Log;
use crate::vault::{Lock, Vault};

type Asked = Arc<Quick<Vec<String>>>;

fn gog(id: &str, title: &str, price: &str, more: Value) -> Value {
    let mut game = json!({"id": id, "slug": title, "title": title, "releaseDate": "2016.02.26",
        "developers": ["Harbor Games"], "publishers": [], "operatingSystems": ["windows", "osx"],
        "price": {"final": format!("${price}"), "base": "$20.00", "discount": "-50%",
            "finalMoney": {"amount": price, "currency": "USD"}},
        "productState": "default", "coverHorizontal": "PICTURES/a.png",
        "storeLink": format!("PAGES/en/game/{id}")});
    game.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    game
}

fn steam(id: u32, title: &str, cents: u32, more: Value) -> Value {
    let price = format!("${}.{:02}", cents / 100, cents % 100);
    let mut game = json!({"appid": id, "name": title, "visible": true, "success": 1,
        "basic_info": {"short_description": "A calm game.", "developers": [{"name": "Harbor Games Ltd."}]},
        "best_purchase_option": {"packageid": id + 1, "final_price_in_cents": cents.to_string(),
            "formatted_final_price": price},
        "release": {"steam_release_date": 1_456_480_800}, "platforms": {"windows": true, "steamos_linux": true},
        "assets": {"asset_url_format": format!("steam/apps/{id}/${{FILENAME}}?t=1"), "main_capsule": "b.png"}});
    game.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    game
}

/// Both stores on one address. Their searches give more than what fits, like the real ones.
async fn stand_in(gogs: Vec<Value>, steams: Vec<Value>) -> (StoreSites, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Asked::default();
    let text = json!(gogs).to_string();
    let text = text
        .replace("PICTURES", &format!("{address}/pictures"))
        .replace("PAGES", &address);
    let gogs: Vec<Value> = serde_json::from_str(&text).unwrap();
    let words = |query: &HashMap<String, String>, name: &str| {
        let text = query.get(name).cloned().unwrap_or_default();
        text.trim_start_matches("like:").to_lowercase()
    };
    let has = |game: &Value, name: &str, words: &str| {
        let title = game[name].as_str().unwrap().to_lowercase();
        words
            .split(' ')
            .next()
            .is_none_or(|word| title.contains(word))
    };
    let catalog = {
        let asked = asked.clone();
        async move |Query(query): Query<HashMap<String, String>>| {
            let words = words(&query, "query");
            asked
                .lock()
                .unwrap()
                .push(format!("gog {words} {}", query["countryCode"]));
            let fits = gogs.iter().filter(|game| has(game, "title", &words));
            Json(json!({"pages": 1, "products": fits.collect::<Vec<_>>()}))
        }
    };
    let lists = {
        let (asked, steams) = (asked.clone(), steams.clone());
        async move |Query(query): Query<HashMap<String, String>>| {
            let words = words(&query, "term");
            asked
                .lock()
                .unwrap()
                .push(format!("steam {words} {}", query["cc"]));
            if words == "busy" {
                return Err(StatusCode::TOO_MANY_REQUESTS);
            }
            let fits = steams
                .iter()
                .filter(|game| has(game, "name", &words))
                .map(|game| {
                    let logo = format!("https://pictures/steam/apps/{}/small.jpg", game["appid"]);
                    json!({"name": game["name"], "logo": logo})
                });
            let page: usize = query["page"].parse().unwrap();
            let items: Vec<_> = fits.skip((page - 1) * 25).take(25).collect();
            Ok(Json(json!({"desc": "", "items": items})))
        }
    };
    let details = async move |Query(query): Query<HashMap<String, String>>| {
        let input: Value = serde_json::from_str(&query["input_json"]).unwrap();
        let ids = input["ids"].as_array().unwrap();
        let fits = steams
            .iter()
            .rev()
            .filter(|game| ids.contains(&json!({"appid": game["appid"]})));
        Json(json!({"response": {"store_items": fits.collect::<Vec<_>>()}}))
    };
    let router = Router::new()
        .route("/catalog", get(catalog))
        .route("/lists", get(lists))
        .route("/details", get(details))
        .route(
            "/pictures/{*file}",
            get(async || ([(header::CONTENT_TYPE, "image/png")], "a picture")),
        );
    tokio::spawn(async move { axum::serve(listener, router).await });
    let sites = StoreSites {
        gog_catalog: format!("{address}/catalog"),
        gog_pages: address.clone(),
        gog_cart: format!("{address}/cart"),
        gog_pictures: format!("{address}/pictures/"),
        steam_lists: format!("{address}/lists"),
        steam_details: format!("{address}/details"),
        steam_pages: address.clone(),
        steam_cart: format!("{address}/cart"),
        steam_pictures: format!("{address}/pictures/"),
    };
    (sites, asked)
}

fn look(stores: &[StoreName], shelf: StoreShelf, query: &str) -> Look {
    Look {
        stores: stores.into(),
        shelf,
        query: query.into(),
        page: 1,
        country: usual_country(),
    }
}

const BOTH: [StoreName; 2] = [StoreName::Gog, StoreName::Steam];

fn open(sites: StoreSites) -> Stores {
    let nowhere = &std::env::temp_dir().join(format!("shelf-play-stores-{}", std::process::id()));
    let vault = Vault::open(nowhere, Lock::default(), Arc::new(Log::open(nowhere)));
    Stores::new(nowhere, sites, Arc::new(vault), None).unwrap()
}

fn offers(game: &StoreGame) -> Vec<(StoreName, &str)> {
    let price = |offer: &'_ StoreOffer| offer.price.clone().map_or("", |price| price.now.leak());
    game.offers
        .iter()
        .map(|offer| (offer.store, price(offer)))
        .collect()
}

#[tokio::test]
async fn both_stores_show_one_game_with_two_prices() {
    let other_picture = json!({"coverHorizontal": "https://elsewhere.example/a.png", "releaseDate": null,
        "developers": ["Somebody"]});
    let (sites, asked) = stand_in(
        vec![
            gog("7", "Steel Sky™ II", "10.00", json!({})),
            gog("8", "Lantern", "5.00", other_picture),
            gog(
                "9",
                "Lost",
                "5.00",
                json!({"storeLink": "https://elsewhere.example/9"}),
            ),
        ],
        vec![
            steam(20, "Tide", 999, json!({})),
            steam(21, "Steel Sky 2", 899, json!({})),
            steam(22, "Lantern", 100, json!({"release": {}})),
            steam(23, "Soon", 100, json!({"is_coming_soon": true})),
            steam(
                24,
                "Gift",
                0,
                json!({"is_free": true, "best_purchase_option": null}),
            ),
            steam(25, "Gone", 100, json!({"visible": false})),
        ],
    )
    .await;
    let stores = open(sites);
    let page = stores.page(&look(&BOTH, StoreShelf::Popular, "")).await;
    let titles: Vec<&str> = page.games.iter().map(|game| game.title.as_str()).collect();
    // In turns. Another studio's Lantern is another game.
    assert_eq!(
        titles,
        [
            "Steel Sky™ II",
            "Tide",
            "Lantern",
            "Lantern",
            "Soon",
            "Gift"
        ]
    );
    let steel = &page.games[0];
    assert_eq!(
        offers(steel),
        [(StoreName::Gog, "$10.00"), (StoreName::Steam, "$8.99")]
    );
    assert_eq!(steel.lowest, Some(StoreName::Steam));
    assert_eq!(steel.year, Some(2016));
    assert_eq!(steel.summary.as_deref(), Some("A calm game."));
    let price = steel.offers[0].price.as_ref().unwrap();
    assert_eq!(
        (price.before.as_deref(), price.percent_off),
        (Some("$20.00"), 50)
    );
    assert_eq!(steel.offers[0].systems, ["windows", "macos"]);
    assert_eq!(offers(&page.games[1]), [(StoreName::Steam, "$9.99")]);
    assert_eq!(page.games[1].lowest, None);
    assert!(page.games[4].offers[0].price.is_none());
    assert!(page.games[5].offers[0].price.as_ref().unwrap().is_free);
    assert!(page.silent.is_empty() && page.next.is_none());
    assert!(page.games.iter().all(|game| game.unknown.is_empty()));

    // The second time nobody is asked.
    let count = asked.lock().unwrap().len();
    assert_eq!(
        stores.page(&look(&BOTH, StoreShelf::Popular, "")).await,
        page
    );
    assert_eq!(asked.lock().unwrap().len(), count);

    let art = steel.art.clone().unwrap();
    assert!(Stores::is_picture(&art));
    let picture = stores.picture(&art).await.unwrap();
    assert_eq!(picture, ("image/png".into(), b"a picture".to_vec()));
    // A store can't send this service elsewhere.
    let elsewhere = page.games[2].art.clone().unwrap();
    assert_eq!(stores.picture(&elsewhere).await, None);
}

#[tokio::test]
async fn one_store_alone_asks_nobody_else() {
    let (sites, asked) = stand_in(
        vec![gog("7", "Steel Sky", "10.00", json!({}))],
        vec![steam(21, "Steel Sky", 899, json!({}))],
    )
    .await;
    let stores = open(sites);
    let page = stores
        .page(&look(&[StoreName::Gog], StoreShelf::Search, "steel"))
        .await;
    assert_eq!(offers(&page.games[0]), [(StoreName::Gog, "$10.00")]);
    assert_eq!(*asked.lock().unwrap(), ["gog steel US"]);
}

#[tokio::test]
async fn a_store_that_does_not_answer_leaves_the_other_one() {
    let (sites, asked) = stand_in(vec![gog("7", "Busy", "10.00", json!({}))], Vec::new()).await;
    let stores = open(sites);
    let page = stores.page(&look(&BOTH, StoreShelf::Search, "busy")).await;
    assert_eq!(page.silent, [StoreName::Steam]);
    assert_eq!(offers(&page.games[0]), [(StoreName::Gog, "$10.00")]);
    assert_eq!(page.games[0].unknown, [StoreName::Steam]);
    // It wanted a rest, and gets one.
    let count = asked.lock().unwrap().len();
    stores.page(&look(&BOTH, StoreShelf::Search, "busy")).await;
    assert_eq!(asked.lock().unwrap().len(), count);
}

#[test]
fn prices_in_different_money_are_not_compared() {
    assert_eq!(Money::new(1, "CDN$ 1.00"), Money::new(1, "C$1.00"));
    assert_eq!(Money::new(1, "9,99€").sign, Money::new(1, "€9.99").sign);
    assert_ne!(Money::new(1, "$9.99").sign, Money::new(1, "€9.99").sign);
}

#[test]
fn a_time_gives_its_year() {
    for (seconds, year) in [
        (0, 1970),
        (-1, 1969),
        (946_684_799, 1999),
        (946_684_800, 2000),
        (1_735_689_599, 2024),
        (1_735_689_600, 2025),
    ] {
        assert_eq!(year_of(seconds), year);
    }
}

#[tokio::test]
async fn pages_go_on_where_the_last_one_ended() {
    // Steam's own pages have another length than ours.
    let no_date =
        json!({"release": {"original_release_date": 0, "steam_release_date": 1_456_480_800}});
    let steams = (1..=60)
        .map(|id| steam(id, &format!("Game {id}"), 100, no_date.clone()))
        .collect();
    let (sites, _) = stand_in(vec![], steams).await;
    let stores = open(sites);
    let mut look = look(&[StoreName::Steam], StoreShelf::Popular, "");
    let mut titles = Vec::new();
    loop {
        let page = stores.page(&look).await;
        assert!(page.games.iter().all(|game| game.year == Some(2016)));
        titles.extend(page.games.into_iter().map(|game| game.title));
        let Some(next) = page.next else { break };
        look.page = next;
    }
    let all: Vec<String> = (1..=60).map(|id| format!("Game {id}")).collect();
    assert_eq!(titles, all);
}

#[tokio::test]
async fn a_bundle_is_not_the_price_of_a_game() {
    let option = |cents: u32, price: &str| json!({"final_price_in_cents": cents.to_string(), "formatted_final_price": price});
    let package = |number: u32, cents: u32, price: &str| {
        let mut option = option(cents, price);
        option["packageid"] = json!(number);
        option
    };
    let bundle = option(1066, "$10.66");
    let options = [
        bundle.clone(),
        package(3, 1499, "$14.99"),
        package(4, 1124, "$11.24"),
    ];
    let more = json!({"best_purchase_option": bundle, "purchase_options": options});
    let (sites, _) = stand_in(vec![], vec![steam(20, "Steel Sky", 0, more)]).await;
    let look = look(&[StoreName::Steam], StoreShelf::Popular, "");
    let page = open(sites).page(&look).await;
    assert_eq!(offers(&page.games[0]), [(StoreName::Steam, "$11.24")]);
}
