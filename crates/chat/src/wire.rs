//! Talks to AI services over the internet or on this computer: the Messages
//! API of Claude, and the chat completions that OpenAI and most others speak.

use crate::service::{Kind, Service};
use serde_json::{json, Value as Json};
use std::{io::{BufRead, BufReader, Read}, time::Duration};

const VERSION: &str = "2026-10-21";
/// Long enough for any answer; a service that sends more is broken.
const LARGEST: u64 = 64 << 20;

pub struct Call {
    pub id: String,
    pub name: String,
    /// None if what the model wrote cannot be read.
    pub args: Option<Json>,
}

#[derive(PartialEq, Debug)]
pub enum End { Done, Tools, TooLong, Declined, Stopped }

pub struct Reply {
    /// As it has to go back with the next message.
    pub message: Option<Json>,
    pub calls: Vec<Call>,
    pub end: End,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(300)))
        .timeout_recv_body(Some(Duration::from_secs(900)))
        // The key is for this address only.
        .max_redirects(0)
        .http_status_as_error(false)
        .build().into()
}

fn signed<T>(r: ureq::RequestBuilder<T>, kind: Kind, key: Option<&str>) -> ureq::RequestBuilder<T> {
    let r = r.header("content-type", "application/json");
    match (kind, key) {
        (Kind::Claude, k) => r.header("anthropic-version", VERSION).header("x-api-key", k.unwrap_or_default()),
        (_, Some(k)) => r.header("authorization", format!("Bearer {k}")),
        (_, None) => r,
    }
}

fn unreachable(s: &Service) -> String {
    if s.is_here() {
        format!("{} does not answer. Is it running on this computer?", s.name)
    } else {
        format!("Could not reach {}. Check the internet connection and try again.", s.name)
    }
}

type Answer = ureq::http::Response<ureq::Body>;

fn checked(s: &Service, answer: Result<Answer, ureq::Error>) -> Result<Answer, String> {
    let mut answer = answer.map_err(|_| unreachable(s))?;
    let code = answer.status().as_u16();
    if (200..300).contains(&code) {
        return Ok(answer);
    }
    let text = answer.body_mut().with_config().limit(1 << 20).read_to_string().unwrap_or_default();
    let j: Json = serde_json::from_str(&text).unwrap_or_default();
    // Gemini wraps its errors in a list.
    let j = if j.is_array() { &j[0] } else { &j };
    let said = [&j["error"]["message"], &j["message"], &j["detail"], &j["error"]].into_iter().find_map(Json::as_str).unwrap_or_default();
    let said: String = said.chars().take(400).collect();
    Err(match code {
        401 | 403 => format!("{} did not accept the key. Check it under Change service. {said}", s.name).trim().into(),
        _ if said.is_empty() => format!("{} cannot answer right now (error {code}).", s.name),
        _ => format!("{} says: {said}", s.name),
    })
}

/// The models someone can choose from. Also shows whether the key works.
pub fn models(s: &Service, key: Option<&str>) -> Result<Vec<String>, String> {
    let url = match s.kind {
        Kind::Claude => format!("{}/v1/models?limit=1000", s.address),
        _ => format!("{}/models", s.address),
    };
    let mut answer = checked(s, signed(agent().get(&url), s.kind, key).call())?;
    let text = answer.body_mut().with_config().limit(16 << 20).read_to_string().map_err(|_| unreachable(s))?;
    let j: Json = serde_json::from_str(&text).unwrap_or_default();
    let list = j["data"].as_array().ok_or_else(|| format!("{} did not say which models it has. Is the address right?", s.name))?;
    let mut found: Vec<(u64, String)> = list.iter().filter_map(|m| Some((m["created"].as_u64().unwrap_or(0), m["id"].as_str()?.to_string()))).collect();
    // Those that make pictures or sound cannot chat.
    let other = ["embed", "tts", "whisper", "dall-e", "image", "moderation", "realtime", "transcribe", "audio", "sora", "ocr", "veo"];
    found.retain(|m| !other.iter().any(|o| m.1.to_lowercase().contains(o)));
    found.sort_by_key(|m| std::cmp::Reverse(m.0));
    found.dedup_by(|a, b| a.1 == b.1);
    if found.is_empty() {
        return Err(format!("{} has no models to chat with yet.", s.name));
    }
    Ok(found.into_iter().map(|m| m.1).collect())
}

pub fn user(text: &str) -> Json {
    json!({ "role": "user", "content": text })
}

pub fn assistant(text: &str) -> Json {
    json!({ "role": "assistant", "content": text })
}

/// What the tools said, for the next message.
pub fn results(kind: Kind, done: &[(String, Result<String, String>)]) -> Vec<Json> {
    match kind {
        Kind::Claude => vec![json!({ "role": "user", "content": done.iter().map(|(id, r)| json!({
            "type": "tool_result", "tool_use_id": id, "is_error": r.is_err(), "content": match r { Ok(s) | Err(s) => s },
        })).collect::<Vec<_>>() })],
        _ => done.iter().map(|(id, r)| json!({
            "role": "tool", "tool_call_id": id, "content": match r { Ok(s) => s.clone(), Err(e) => format!("Error: {e}") },
        })).collect(),
    }
}

/// The next answer. `say` gets the words as they come; `over` tells when nobody wants them any more.
pub fn ask(s: &Service, key: Option<&str>, intro: &str, tools: &Json, history: &[Json], say: &mut dyn FnMut(&str), over: &dyn Fn() -> bool) -> Result<Reply, String> {
    let tools = tools.as_array().map(Vec::as_slice).unwrap_or_default();
    let (url, body) = match s.kind {
        Kind::Claude => (format!("{}/v1/messages", s.address), json!({
            "model": s.model, "max_tokens": 32000, "stream": true, "system": intro, "messages": history,
            "cache_control": { "type": "ephemeral" },
            "tools": tools.iter().map(|t| json!({ "name": t["name"], "description": t["description"], "input_schema": t["inputSchema"] })).collect::<Vec<_>>(),
        })),
        _ => (format!("{}/chat/completions", s.address), json!({
            "model": s.model, "stream": true,
            "messages": std::iter::once(&json!({ "role": "system", "content": intro })).chain(history).collect::<Vec<_>>(),
            "tools": tools.iter().map(|t| json!({ "type": "function", "function": { "name": t["name"], "description": t["description"], "parameters": t["inputSchema"] } })).collect::<Vec<_>>(),
        })),
    };
    let answer = checked(s, signed(agent().post(&url), s.kind, key).send(body.to_string()))?;
    let mut lines = BufReader::new(answer.into_body().into_reader().take(LARGEST));
    let mut parts: Box<dyn Parts> = if s.kind == Kind::Claude { Box::<Claude>::default() } else { Box::<OpenAi>::default() };
    let mut line = vec![];
    loop {
        if over() {
            return Ok(Reply { message: None, calls: vec![], end: End::Stopped });
        }
        line.clear();
        match lines.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => return Err("The connection was lost during the answer. Try again.".into()),
        }
        let text = String::from_utf8_lossy(&line);
        let Some(data) = text.trim_end().strip_prefix("data:").map(str::trim) else { continue };
        if data == "[DONE]" {
            break;
        }
        let Ok(j) = serde_json::from_str::<Json>(data) else { continue };
        if let Some(e) = j.get("error").filter(|e| !e.is_null()) {
            return Err(format!("{} says: {}", s.name, e["message"].as_str().or(e.as_str()).unwrap_or("it cannot answer right now")));
        }
        if parts.take(&j, say) {
            break;
        }
    }
    parts.done().ok_or_else(|| "The connection was lost during the answer. Try again.".into())
}

/// Puts an answer together from its pieces.
trait Parts {
    /// True if this was the last one.
    fn take(&mut self, j: &Json, say: &mut dyn FnMut(&str)) -> bool;
    /// None if the end never came.
    fn done(&mut self) -> Option<Reply>;
}

fn add(to: &mut Json, more: &str) {
    match to {
        Json::String(s) => s.push_str(more),
        _ => *to = json!(more),
    }
}

/// Tools without values may come with nothing at all.
fn arguments(text: &str) -> Option<Json> {
    if text.trim().is_empty() { Some(json!({})) } else { serde_json::from_str(text).ok().filter(Json::is_object) }
}

#[derive(Default)]
struct Claude {
    /// Every block, with the arguments of a tool as text next to it.
    blocks: Vec<(Json, String)>,
    end: Option<String>,
}

impl Parts for Claude {
    fn take(&mut self, j: &Json, say: &mut dyn FnMut(&str)) -> bool {
        match j["type"].as_str().unwrap_or_default() {
            "content_block_start" => {
                if let Some(t) = j["content_block"]["text"].as_str().filter(|t| !t.is_empty()) {
                    say(t);
                }
                self.blocks.push((j["content_block"].clone(), String::new()));
            }
            "content_block_delta" => {
                let i = j["index"].as_u64().unwrap_or(0) as usize;
                let Some((block, args)) = self.blocks.get_mut(i) else { return false };
                let d = &j["delta"];
                let text = |k: &str| d[k].as_str().unwrap_or_default();
                match d["type"].as_str().unwrap_or_default() {
                    "text_delta" => {
                        say(text("text"));
                        add(&mut block["text"], text("text"));
                    }
                    "input_json_delta" => args.push_str(text("partial_json")),
                    "thinking_delta" => add(&mut block["thinking"], text("thinking")),
                    "signature_delta" => add(&mut block["signature"], text("signature")),
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(s) = j["delta"]["stop_reason"].as_str() {
                    self.end = Some(s.into());
                }
            }
            "message_stop" => return true,
            _ => {}
        }
        false
    }

    fn done(&mut self) -> Option<Reply> {
        let end = match self.end.take()?.as_str() {
            "tool_use" => End::Tools,
            "max_tokens" | "model_context_window_exceeded" => End::TooLong,
            "refusal" => End::Declined,
            _ => End::Done,
        };
        let mut calls = vec![];
        let blocks: Vec<Json> = std::mem::take(&mut self.blocks).into_iter().filter_map(|(mut b, args)| {
            if b["type"] == "tool_use" {
                // Half a call cannot go back.
                if end != End::Tools {
                    return None;
                }
                let args = arguments(&args);
                b["input"] = args.clone().unwrap_or(json!({}));
                calls.push(Call { id: b["id"].as_str().unwrap_or_default().into(), name: b["name"].as_str().unwrap_or_default().into(), args });
            }
            (b["type"] != "text" || b["text"] != "").then_some(b)
        }).collect();
        let message = (end != End::Declined && !blocks.is_empty()).then(|| json!({ "role": "assistant", "content": blocks }));
        Some(Reply { message, calls, end })
    }
}

#[derive(Default)]
struct OpenAi {
    text: String,
    thoughts: String,
    calls: Vec<Json>,
    end: Option<String>,
}

impl Parts for OpenAi {
    fn take(&mut self, j: &Json, say: &mut dyn FnMut(&str)) -> bool {
        let choice = &j["choices"][0];
        let d = &choice["delta"];
        let mut more = |t: &str| {
            say(t);
            self.text.push_str(t);
        };
        match &d["content"] {
            Json::String(t) if !t.is_empty() => more(t),
            // Mistral sends pieces of several kinds.
            Json::Array(a) => a.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).for_each(more),
            _ => {}
        }
        // Some want their thoughts back with the results of tools.
        self.thoughts.push_str(d["reasoning_content"].as_str().unwrap_or_default());
        for c in d["tool_calls"].as_array().into_iter().flatten() {
            let i = match c["index"].as_u64() {
                Some(i) => i as usize,
                // Without numbers, one with an id is a new one.
                None if c["id"].is_string() || self.calls.is_empty() => self.calls.len(),
                None => self.calls.len() - 1,
            };
            if i > 200 {
                continue;
            }
            while self.calls.len() <= i {
                self.calls.push(json!({ "type": "function", "function": { "name": "", "arguments": "" } }));
            }
            let call = &mut self.calls[i];
            for part in ["name", "arguments"] {
                match &c["function"][part] {
                    Json::String(t) => add(&mut call["function"][part], t),
                    // Some send the values as they are instead of as text.
                    Json::Object(o) => call["function"][part] = json!(Json::Object(o.clone()).to_string()),
                    _ => {}
                }
            }
            // Gemini needs its own additions back.
            for (k, v) in c.as_object().into_iter().flatten().filter(|(k, v)| !matches!(k.as_str(), "function" | "index" | "type") && !v.is_null() && **v != "") {
                call[k] = v.clone();
            }
        }
        if let Some(s) = choice["finish_reason"].as_str() {
            self.end = Some(s.into());
        }
        false
    }

    fn done(&mut self) -> Option<Reply> {
        let end = match (self.end.take()?.as_str(), self.calls.is_empty()) {
            ("length", _) => End::TooLong,
            ("content_filter", _) => End::Declined,
            (_, false) => End::Tools,
            _ => End::Done,
        };
        if end != End::Tools {
            self.calls.clear();
        }
        let mut calls = vec![];
        for (i, c) in self.calls.iter_mut().enumerate() {
            if !c["id"].is_string() {
                c["id"] = json!(format!("call_{i}"));
            }
            let args = arguments(c["function"]["arguments"].as_str().unwrap_or_default());
            if args.is_none() || c["function"]["arguments"] == "" {
                c["function"]["arguments"] = json!("{}");
            }
            calls.push(Call { id: c["id"].as_str().unwrap_or_default().into(), name: c["function"]["name"].as_str().unwrap_or_default().into(), args });
        }
        let message = (end != End::Declined && (!self.text.is_empty() || !calls.is_empty())).then(|| {
            let mut m = assistant(&self.text);
            if !self.calls.is_empty() {
                m["tool_calls"] = json!(self.calls);
                if !self.thoughts.is_empty() {
                    m["reasoning_content"] = json!(self.thoughts);
                }
            }
            m
        });
        Some(Reply { message, calls, end })
    }
}
