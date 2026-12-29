//! Asks Claude to write the history of one game from what it finds on the web.
//!
//! Nobody checks an answer before the owner reads it. So an event only stays when Claude really found one of
//! the pages that it names for it.

use std::collections::HashSet;

use anthropic::types::beta::messages::{
    BetaCacheControlEphemeral, BetaContentBlock, BetaFallbacksParam, BetaJsonOutputFormat,
    BetaMessage, BetaMessageParam, BetaOutputConfig, BetaStopReason, BetaThinkingConfigAdaptive,
    BetaWebFetchTool20260318, BetaWebFetchToolResultBlockContent, BetaWebSearchTool20260318,
    BetaWebSearchToolResultBlockContent, MessageCreateParams,
};
use anthropic::{ApiErrorKind, CallError, Client};
use domain::{Category, Chapter, Event, Evidence, Id, Precision, Story};
use schemars::JsonSchema;
use serde::Deserialize;

const MODEL: &str = "claude-opus-5-6";
/// Another model takes over when a safety check stops this one by mistake.
const FALLBACK: &str = "server-side-fallback-2026-07-01";
/// Holds the longest history and the thoughts before it.
const MOST_TOKENS: i64 = 32_000;
/// These keep the price of one history in bounds.
const MOST_SEARCHES: i64 = 8;
const MOST_PAGES: i64 = 6;
const MOST_OF_A_PAGE: i64 = 15_000;
/// A long search comes in parts.
const MOST_PARTS: usize = 4;
/// Fewer events than this tell no story.
const FEWEST_EVENTS: usize = 3;

const NO_CREDIT: &str = "Your account at Anthropic has no credit. Claude's API is paid apart from a \
    Claude subscription. Add credit at platform.claude.com, under Billing.";

/// US cents for a million tokens, and for one search. Another model may differ a little.
const INPUT: f64 = 400.0;
const OUTPUT: f64 = 2_000.0;
const CACHE_READ: f64 = 20.0;
const CACHE_WRITE: f64 = 500.0;
const SEARCH: f64 = 1.0;

const RULES: &str = "\
You write the history of one video game for the home cinema app of somebody who owns it. They read it on a TV, \
from the sofa, one event at a time.

Search the web first, and open the pages that matter. Prefer interviews with the makers, magazines of the \
time, the makers' and publishers' own pages, store pages and archives. Write only what those pages say. When \
pages disagree about a date, use the most reliable one, or give only the year.

Write 8 to 16 events in 2 to 5 chapters, in the order in which they happened: how the game was made, its \
announcement, its releases on each system, what players and critics made of it, expansions and large patches, \
new editions, and what became of it later. Leave out what you found no page for. A short true history is \
better than a long one.

For each event:
- title: a few words that make somebody curious, without a full stop.
- date: as exact as the pages are, and never more exact: 1994, 1994-03 or 1994-03-07. Null when no page \
gives one.
- summary: one sentence.
- body: two to five sentences in plain language, in your own words. No quotes longer than a few words, no \
lists, no links and no HTML.
- sources: the pages that say it, with their exact addresses as you found them. An event with an address \
that you did not find is thrown away.
- featured: true for the four to six events that somebody should see first.

If the pages are about another game with a similar name, or you find too little, set found to false and leave \
the chapters empty.";

/// What Claude fills in.
#[derive(Debug, Deserialize, JsonSchema)]
struct Answer {
    /// Whether there are reliable pages about exactly this game.
    found: bool,
    /// What makes the history of this game worth reading, in a few words. It stands after the game's name.
    subtitle: String,
    /// One or two sentences that open the history.
    introduction: String,
    chapters: Vec<AnswerChapter>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct AnswerChapter {
    title: String,
    events: Vec<AnswerEvent>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct AnswerEvent {
    title: String,
    /// YYYY, YYYY-MM, YYYY-MM-DD or null.
    date: Option<String>,
    /// Whether the pages only give the date roughly.
    approximate: bool,
    category: AnswerCategory,
    featured: bool,
    summary: String,
    body: String,
    sources: Vec<AnswerSource>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct AnswerSource {
    /// The name of the page and of who published it.
    label: String,
    url: String,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum AnswerCategory {
    Development,
    Announcement,
    Release,
    PlatformRelease,
    Preservation,
    DrmFreeMilestone,
    Remaster,
    Expansion,
    Patch,
    Community,
    Trailer,
    Award,
    Cancellation,
    Other,
}

impl From<AnswerCategory> for Category {
    fn from(category: AnswerCategory) -> Self {
        match category {
            AnswerCategory::Development => Self::Development,
            AnswerCategory::Announcement => Self::Announcement,
            AnswerCategory::Release => Self::Release,
            AnswerCategory::PlatformRelease => Self::PlatformRelease,
            AnswerCategory::Preservation => Self::Preservation,
            AnswerCategory::DrmFreeMilestone => Self::DrmFreeMilestone,
            AnswerCategory::Remaster => Self::Remaster,
            AnswerCategory::Expansion => Self::Expansion,
            AnswerCategory::Patch => Self::Patch,
            AnswerCategory::Community => Self::Community,
            AnswerCategory::Trailer => Self::Trailer,
            AnswerCategory::Award => Self::Award,
            AnswerCategory::Cancellation => Self::Cancellation,
            AnswerCategory::Other => Self::Other,
        }
    }
}

/// The game to write about.
#[derive(Clone, Debug)]
pub struct Game {
    pub work: Id,
    pub title: String,
    /// The history that a new one replaces, so that the owner's place in it can be kept.
    pub history: Option<Id>,
    /// What tells it apart from others with that name.
    pub facts: Vec<String>,
}

#[derive(Debug)]
pub struct Written {
    pub story: Story,
    /// How many events had no page behind them.
    pub left_out: usize,
}

/// Why there is no history. The words are for the owner.
#[derive(Debug)]
pub struct NotWritten {
    pub reason: String,
    /// The next game would end the same way.
    pub is_general: bool,
}

impl NotWritten {
    fn only_this(reason: &str) -> Self {
        Self {
            reason: reason.into(),
            is_general: false,
        }
    }
}

impl From<CallError> for NotWritten {
    /// An error can quote what was sent, so its text never goes into the log. The owner only sees the text of a
    /// request that was not taken, because nothing else says what to do about it.
    fn from(error: CallError) -> Self {
        let general = |reason: &str| Self {
            reason: reason.into(),
            is_general: true,
        };
        match error {
            CallError::Api(error) => match error.kind() {
                ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied => {
                    general("Claude refuses your key. Check it under Online services.")
                }
                ApiErrorKind::PaymentRequired => general(NO_CREDIT),
                ApiErrorKind::RateLimit => {
                    general("Your account at Anthropic is at its limit. Try again later.")
                }
                ApiErrorKind::BadRequest => Self {
                    reason: not_taken(error.message().unwrap_or_default()),
                    is_general: true,
                },
                _ => general("Claude is too busy now. Try again later."),
            },
            CallError::Request(_) => {
                general("The key for Claude can't be used. Check it under Online services.")
            }
            CallError::Timeout(_) | CallError::Connection(_) => {
                general("Claude can't be reached. Is this computer online?")
            }
            _ => Self::only_this("The connection to Claude broke off. Try again."),
        }
    }
}

/// Accounts without credit get no error code of their own, so only the words tell.
fn not_taken(message: &str) -> String {
    let small = message.to_lowercase();
    if small.contains("credit balance") {
        return NO_CREDIT.into();
    }
    if small.contains("usage limit") || small.contains("spend limit") {
        return "Your account at Anthropic reached its spending limit. Raise it at \
                platform.claude.com, under Billing."
            .into();
    }
    if small.contains("data retention") {
        return "Your account at Anthropic keeps no data, and this Claude needs that. Change it at \
                platform.claude.com, under Privacy."
            .into();
    }
    if small.contains("not enabled") && (small.contains("search") || small.contains("fetch")) {
        return "Your account at Anthropic does not let Claude search the web. Allow it at \
                platform.claude.com, under Capabilities."
            .into();
    }
    let said: String = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if said.is_empty() {
        return "Claude did not take the request, and gave no reason.".into();
    }
    format!(
        "Claude did not take the request. It says: {}",
        short(&said, 240)
    )
}

/// `cents` grows with every answer, also when no history comes out of it.
pub async fn write(
    site: &str,
    key: &str,
    game: &Game,
    cents: &mut f64,
) -> Result<Written, NotWritten> {
    let client = Client::builder().base_url(site).api_key(key).build();
    let client = client.map_err(|_| {
        NotWritten::only_this("The key for Claude can't be used. Check it under Online services.")
    })?;
    let mut question = format!("The game: {}", game.title);
    for fact in &game.facts {
        question.push('\n');
        question.push_str(fact);
    }
    let mut params =
        MessageCreateParams::new(MODEL, [BetaMessageParam::user(question)], MOST_TOKENS)
            .system(RULES)
            .thinking(BetaThinkingConfigAdaptive::new())
            .output_config(
                BetaOutputConfig::new()
                    .effort(anthropic::types::beta::messages::BetaEffortLevel::Medium)
                    .format(BetaJsonOutputFormat::for_type::<Answer>()),
            )
            .cache_control(BetaCacheControlEphemeral::new())
            .add_tool(BetaWebSearchTool20260318::new().max_uses(MOST_SEARCHES))
            .add_tool(
                BetaWebFetchTool20260318::new()
                    .max_uses(MOST_PAGES)
                    .max_content_tokens(MOST_OF_A_PAGE),
            )
            .add_beta(FALLBACK)
            .fallbacks(BetaFallbacksParam::Default);
    let mut pages = HashSet::new();
    for _ in 0..MOST_PARTS {
        let stream = client.beta().messages().create_stream(&params).accumulate();
        let reply =
            stream.await?.final_message().await.map_err(|_| {
                NotWritten::only_this("The connection to Claude broke off. Try again.")
            })?;
        *cents += price(&reply);
        pages.extend(found_pages(&reply));
        match &reply.stop_reason {
            Some(BetaStopReason::EndTurn) => {
                let answer = reply.parse_output::<Answer>();
                let answer = answer.map_err(|_| {
                    NotWritten::only_this("Claude's answer can't be read. Try again.")
                })?;
                return tell(game, answer, &pages);
            }
            // What came before another model took over can't be sent back as it is.
            Some(BetaStopReason::PauseTurn)
                if reply.content.iter().all(|block| block.kind() != "fallback") =>
            {
                if let Some(container) = &reply.container {
                    params = params.container(container.id.as_str());
                }
                params = params.add_message(reply);
            }
            Some(BetaStopReason::Refusal) => {
                return Err(NotWritten::only_this(
                    "Claude does not write about this game.",
                ));
            }
            _ => return Err(NotWritten::only_this("Claude did not finish. Try again.")),
        }
    }
    Err(NotWritten::only_this("Claude did not finish. Try again."))
}

#[expect(clippy::cast_precision_loss, reason = "these are small numbers")]
fn price(reply: &BetaMessage) -> f64 {
    let usage = &reply.usage;
    let tokens = |count: i64, cents: f64| count as f64 * cents / 1_000_000.0;
    let searches = usage
        .server_tool_use
        .as_ref()
        .map_or(0, |tools| tools.web_search_requests);
    tokens(usage.input_tokens, INPUT)
        + tokens(usage.output_tokens, OUTPUT)
        + tokens(usage.cache_read_input_tokens.unwrap_or(0), CACHE_READ)
        + tokens(usage.cache_creation_input_tokens.unwrap_or(0), CACHE_WRITE)
        + searches as f64 * SEARCH
}

/// The addresses of all pages that the searches gave.
fn found_pages(reply: &BetaMessage) -> Vec<String> {
    let mut pages = Vec::new();
    for block in &reply.content {
        match block {
            BetaContentBlock::WebSearchToolResult(block) => {
                if let BetaWebSearchToolResultBlockContent::Results(results) = &block.content {
                    pages.extend(results.iter().map(|page| same_page(&page.url)));
                }
            }
            BetaContentBlock::WebFetchToolResult(block) => {
                if let BetaWebFetchToolResultBlockContent::Result(page) = &block.content {
                    pages.push(same_page(&page.url));
                }
            }
            _ => {}
        }
    }
    pages
}

/// Two addresses of one page are the same after this.
fn same_page(address: &str) -> String {
    let address = address.split('#').next().unwrap_or_default();
    let address = address
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.");
    address.trim_end_matches('/').to_lowercase()
}

fn tell(game: &Game, answer: Answer, pages: &HashSet<String>) -> Result<Written, NotWritten> {
    const TOO_LITTLE: &str = "Claude found too little about this game.";
    if !answer.found {
        return Err(NotWritten::only_this(TOO_LITTLE));
    }
    let mut names = Names::default();
    let mut left_out = 0;
    let mut chapters = Vec::new();
    for chapter in answer.chapters {
        let mut events = Vec::new();
        for event in chapter.events {
            match event_of(event, pages, &mut names) {
                Some(event) => events.push(event),
                None => left_out += 1,
            }
        }
        chapters.push(Chapter {
            id: names.id(&chapter.title, "chapter"),
            title: short(&chapter.title, 120),
            events,
        });
    }
    let title = format!(
        "{} • {}",
        short(&game.title, 80),
        short(&answer.subtitle, 60)
    );
    let mut story = Story {
        schema_version: 1,
        id: match &game.history {
            Some(id) => id.clone(),
            None => id(&format!("t-{}", game.work)),
        },
        work_id: game.work.clone(),
        title: title.trim_end_matches(" • ").into(),
        introduction: short(&answer.introduction, 2_000),
        chapters,
    };
    left_out += drop_what_breaks_the_rules(&mut story);
    if story.events().count() < FEWEST_EVENTS {
        return Err(NotWritten::only_this(TOO_LITTLE));
    }
    Ok(Written { story, left_out })
}

fn event_of(event: AnswerEvent, pages: &HashSet<String>, names: &mut Names) -> Option<Event> {
    let sources: Vec<_> = event
        .sources
        .into_iter()
        .filter(|source| pages.contains(&same_page(&source.url)))
        .map(|source| Evidence::Link {
            label: short(&source.label, 200),
            url: source.url.trim().replacen("http://", "https://", 1),
        })
        .take(24)
        .collect();
    if sources.is_empty() {
        return None;
    }
    let precision = match event.date.as_ref().map(String::len) {
        None => Precision::Unknown,
        Some(4) => Precision::Year,
        Some(7) => Precision::Month,
        Some(_) => Precision::Day,
    };
    Some(Event {
        id: names.id(&event.title, "event"),
        title: short(&event.title, 200),
        display_date: spoken_date(event.date.as_deref(), event.approximate),
        date: event.date,
        precision,
        approximate: event.approximate,
        category: event.category.into(),
        featured: event.featured,
        summary: short(&event.summary, 1_000),
        body: short(&event.body, 10_000),
        sources,
        artifacts: Vec::new(),
        play_work_id: None,
        edition_id: None,
    })
}

/// Takes out each event with a problem, and then the chapters without any. Returns how many events that were.
fn drop_what_breaks_the_rules(story: &mut Story) -> usize {
    let document = serde_json::to_value(&*story).unwrap_or_default();
    let broken: HashSet<(usize, usize)> = history_model::problems(&document)
        .iter()
        .filter_map(|problem| {
            let mut path = problem.path.strip_prefix("/chapters/")?.split('/');
            let chapter = path.next()?.parse().ok()?;
            (path.next()? == "events").then_some(())?;
            Some((chapter, path.next()?.parse().ok()?))
        })
        .collect();
    for (c, chapter) in story.chapters.iter_mut().enumerate() {
        let mut e = 0;
        chapter.events.retain(|_| {
            e += 1;
            !broken.contains(&(c, e - 1))
        });
    }
    story.chapters.retain(|chapter| !chapter.events.is_empty());
    broken.len()
}

/// Gives every part of a history a name of its own.
#[derive(Default)]
struct Names(HashSet<String>);

impl Names {
    fn id(&mut self, title: &str, otherwise: &str) -> Id {
        let mut name = String::new();
        for letter in title.to_lowercase().chars() {
            if letter.is_ascii_alphanumeric() {
                name.push(letter);
            } else if !name.is_empty() && !name.ends_with('-') {
                name.push('-');
            }
        }
        name.truncate(48);
        let name = name.trim_matches('-');
        let name = if name.starts_with(|first: char| first.is_ascii_lowercase()) {
            name.to_owned()
        } else {
            format!("{otherwise}-{name}")
                .trim_end_matches('-')
                .to_owned()
        };
        let mut unique = name.clone();
        let mut count = 1;
        while !self.0.insert(unique.clone()) {
            count += 1;
            unique = format!("{name}-{count}");
        }
        id(&unique)
    }
}

/// The caller only uses letters that an ID may have.
fn id(name: &str) -> Id {
    let name: String = name.chars().take(64).collect();
    Id::try_from(name).expect("the letters are checked")
}

/// Cuts a text that is too long for its place at a word.
fn short(text: &str, most: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= most {
        return text.into();
    }
    let start: String = text.chars().take(most - 1).collect();
    let end = start.rfind(' ').unwrap_or(start.len());
    format!("{}…", &start[..end])
}

fn spoken_date(date: Option<&str>, approximate: bool) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let Some(date) = date else {
        return "Date unknown".into();
    };
    let mut parts = date.split('-');
    let year = parts.next().unwrap_or_default();
    let mut number = || parts.next()?.parse::<usize>().ok();
    let month = number().and_then(|month| MONTHS.get(month.checked_sub(1)?));
    let text = match (month, number()) {
        (Some(month), Some(day)) => format!("{month} {day}, {year}"),
        (Some(month), None) => format!("{month} {year}"),
        _ => year.to_owned(),
    };
    // Never longer than its place, whatever the date was.
    short(
        &if approximate {
            format!("Around {text}")
        } else {
            text
        },
        80,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(title: &str, date: Option<&str>, url: &str) -> AnswerEvent {
        AnswerEvent {
            title: title.into(),
            date: date.map(Into::into),
            approximate: false,
            category: AnswerCategory::Release,
            featured: true,
            summary: "Something happened.".into(),
            body: "It happened.".into(),
            sources: vec![AnswerSource {
                label: "A page".into(),
                url: url.into(),
            }],
        }
    }

    fn game() -> Game {
        Game {
            work: id("steel-sky"),
            title: "Beneath a Steel Sky".into(),
            history: None,
            facts: Vec::new(),
        }
    }

    fn answer(events: Vec<AnswerEvent>) -> Answer {
        Answer {
            found: true,
            subtitle: "A road".into(),
            introduction: "It begins.".into(),
            chapters: vec![
                AnswerChapter {
                    title: "1994".into(),
                    events,
                },
                AnswerChapter {
                    title: "Nothing here".into(),
                    events: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn an_event_stays_only_with_a_page_that_was_found() {
        let pages = HashSet::from([same_page("https://www.example.com/Story/#part")]);
        let known = "https://example.com/story";
        let events = vec![
            event("Same name", Some("1994-03-07"), known),
            event("Same name", Some("1994-03"), known),
            event("Same name", None, known),
            event("Invented", Some("1995"), "https://example.com/other"),
            event("No such day", Some("1995-02-30"), known),
        ];
        let written = tell(&game(), answer(events), &pages).unwrap();
        assert_eq!(written.left_out, 2);
        let story = written.story;
        assert_eq!(story.title, "Beneath a Steel Sky • A road");
        assert_eq!(story.chapters.len(), 1);
        assert_eq!(story.chapters[0].id.as_str(), "chapter-1994");
        let said: Vec<_> = story
            .events()
            .map(|event| (event.id.as_str(), event.display_date.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                ("same-name", "March 7, 1994"),
                ("same-name-2", "March 1994"),
                ("same-name-3", "Date unknown"),
            ]
        );
        let document = serde_json::to_value(&story).unwrap();
        assert_eq!(history_model::problems(&document), []);
    }

    #[test]
    fn too_little_is_no_history() {
        let pages = HashSet::from([same_page("https://example.com/a")]);
        let one = vec![event("One", None, "https://example.com/a")];
        assert!(!tell(&game(), answer(one), &pages).unwrap_err().is_general);
        let mut unknown = answer(Vec::new());
        unknown.found = false;
        assert!(tell(&game(), unknown, &pages).is_err());
    }

    #[test]
    fn a_request_that_is_not_taken_says_why() {
        let low = "Your credit balance is too low to access the Anthropic API.";
        assert_eq!(not_taken(low), NO_CREDIT);
        let web = not_taken("Web search is not enabled for this organization.");
        assert!(web.contains("Capabilities"), "{web}");
        let other = not_taken("output_config.format:\n  no such thing");
        assert!(other.ends_with("It says: output_config.format: no such thing"));
        assert!(not_taken("").ends_with("gave no reason."));
    }

    #[test]
    fn long_texts_end_at_a_word() {
        assert_eq!(short("one two three", 13), "one two three");
        assert_eq!(short("one two three", 10), "one two…");
        assert_eq!(spoken_date(Some("1994"), true), "Around 1994");
    }
}
