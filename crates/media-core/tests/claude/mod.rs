//! Stands in for Claude: finds one page about every game, and tells the same story about all of them.

use std::time::Duration;

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

pub const KEY: &str = "claude-key";
const PAGE: &str = "https://example.com/making-of";

/// The library of Anthropic sends it the second way.
pub fn has_key(headers: &HeaderMap) -> bool {
    let is_bearer =
        |key: &header::HeaderValue| key.as_bytes().strip_prefix(b"Bearer ") == Some(KEY.as_bytes());
    headers.get("x-api-key").is_some_and(|key| key == KEY)
        || headers.get(header::AUTHORIZATION).is_some_and(is_bearer)
}

fn event(title: &str, date: &str, page: &str) -> Value {
    json!({
        "title": title, "date": date, "approximate": false, "category": "development",
        "featured": true, "summary": format!("{title}, in one sentence."),
        "body": "A small team made it in two years. Nobody expected that so many people would play it.",
        "sources": [{"label": "The making of", "url": page}],
    })
}

/// Answers `POST /v1/messages` as a stream.
pub async fn messages(headers: HeaderMap, body: String) -> Response {
    if !has_key(&headers) {
        let error = json!({"type": "error",
            "error": {"type": "authentication_error", "message": "invalid x-api-key"}});
        return (StatusCode::UNAUTHORIZED, axum::Json(error)).into_response();
    }
    let asked: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(asked["model"], "claude-opus-5-6");
    let messages = asked["messages"].as_array().unwrap();
    let question = messages[0]["content"].to_string();
    // Long enough to see that it is being written.
    tokio::time::sleep(Duration::from_millis(700)).await;
    let search = json!({"type": "server_tool_use", "id": "srvtoolu_1", "name": "web_search",
        "input": {"query": "making of"}});
    let results = json!({"type": "web_search_tool_result", "tool_use_id": "srvtoolu_1", "content": [
        {"type": "web_search_result", "url": PAGE, "title": "The making of", "page_age": null,
         "encrypted_content": "abc"}]});
    // The first part only searches.
    if messages.len() == 1 {
        return stream(&[search, results], "pause_turn");
    }
    let answer = json!({
        "found": !question.contains("Tide"),
        "subtitle": "How it came to be",
        "introduction": "Two people, one idea and a very small office.",
        "chapters": [{"title": "The beginning", "events": [
            event("An idea on a napkin", "1992", PAGE),
            event("The first room works", "1993-10", PAGE),
            event("Made up by nobody", "1993-11", "https://example.com/invented"),
        ]}, {"title": "Out in the world", "events": [
            event("It is in the shops", "1994-03-07", PAGE),
        ]}],
    });
    let text = json!({"type": "text", "text": answer.to_string()});
    stream(&[text], "end_turn")
}

fn stream(blocks: &[Value], stop: &str) -> Response {
    let mut events = vec![json!({"type": "message_start", "message": {
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
        "content": [], "stop_reason": null, "stop_sequence": null,
        "usage": {"input_tokens": 25_000, "output_tokens": 1},
    }})];
    for (index, block) in blocks.iter().enumerate() {
        let mut start = block.clone();
        let mut deltas = Vec::new();
        if let Some(text) = block["text"].as_str() {
            deltas.push(json!({"type": "text_delta", "text": text}));
            start["text"] = "".into();
        }
        if block["type"] == "server_tool_use" {
            let input = block["input"].to_string();
            deltas.push(json!({"type": "input_json_delta", "partial_json": input}));
            start["input"] = json!({});
        }
        events.push(json!({"type": "content_block_start", "index": index, "content_block": start}));
        for delta in deltas {
            events.push(json!({"type": "content_block_delta", "index": index, "delta": delta}));
        }
        events.push(json!({"type": "content_block_stop", "index": index}));
    }
    events.push(json!({"type": "message_delta",
        "delta": {"stop_reason": stop, "stop_sequence": null},
        "usage": {"input_tokens": 25_000, "output_tokens": 5_000,
            "server_tool_use": {"web_search_requests": 1, "web_fetch_requests": 0}}}));
    events.push(json!({"type": "message_stop"}));
    let text: String = events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect();
    ([(header::CONTENT_TYPE, "text/event-stream")], text).into_response()
}
