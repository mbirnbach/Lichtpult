//! Chats with services and programs that only pretend to be clever.

use lichtpult_chat::{keys::{Keys, Memory}, models, service::{Kind, Service}, Chat, Line, Mode, Step};
use lichtpult_core::{Cue, Page, Show};
use lichtpult_live::Live;
use serde_json::{json, Value as Json};
use std::{sync::{atomic::{AtomicBool, Ordering}, mpsc::{channel, Receiver}, Arc}, time::{Duration, Instant}};
use uuid::Uuid;

fn show() -> Show {
    let id = Uuid::from_u128(30);
    let mut s = Show::default();
    s.cues.insert(id, serde_json::from_value::<Cue>(json!({
        "id": id, "name": "Half", "presets": [], "fade_in": 0.0, "fade_out": 0.0, "hold": null, "priority": [0, 0, 0], "group": null, "flash": false, "sticky": false, "level": 1.0,
    })).unwrap());
    s.pages.push(serde_json::from_value::<Page>(json!({ "name": "Main", "cues": [id], "frames": [], "buttons": [], "fade": 0.0, "cuelist": [] })).unwrap());
    s
}

struct Desk { live: Arc<Live>, chat: Chat, allowed: Arc<AtomicBool>, keys: Arc<Memory> }

fn desk() -> Desk {
    let (live, _) = Live::start(Arc::new(show()));
    let (allowed, keys) = (Arc::new(AtomicBool::new(true)), Arc::new(Memory::default()));
    let folder = std::env::temp_dir().join(format!("lichtpult-chat-{}", Uuid::new_v4()));
    Desk { chat: Chat::new(live.clone(), allowed.clone(), keys.clone(), folder), live, allowed, keys }
}

impl Desk {
    fn cue_is_on(&self) -> bool {
        self.live.state_json()["cues_on"].to_string().contains("Half")
    }

    fn until(&self, what: &str, ok: impl Fn(&[Line]) -> bool) -> Vec<Line> {
        let start = Instant::now();
        loop {
            let l = self.chat.lines();
            if ok(&l) {
                return l;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{what} did not happen: {l:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn quiet(&self) -> Vec<Line> {
        self.until("the end", |_| !self.chat.is_busy())
    }

    fn asks(&self) -> usize {
        let l = self.until("a question", |l| l.iter().any(asks));
        l.iter().position(asks).unwrap()
    }
}

fn asks(l: &Line) -> bool {
    matches!(l, Line::Tool { step: Step::Asks, .. } | Line::Own { step: Step::Asks, .. })
}

/// Gives these answers, one after the other, and passes on what it was asked.
fn service(answers: Vec<(u16, String)>) -> (String, Receiver<(String, Vec<(String, String)>, Json)>) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let at = server.server_addr().to_ip().unwrap();
    let (tx, rx) = channel();
    std::thread::spawn(move || for (code, body) in answers {
        let Ok(mut r) = server.recv() else { return };
        let mut text = String::new();
        let _ = r.as_reader().read_to_string(&mut text);
        let headers = r.headers().iter().map(|h| (h.field.to_string().to_lowercase(), h.value.to_string())).collect();
        let _ = tx.send((r.url().to_string(), headers, serde_json::from_str(&text).unwrap_or_default()));
        let _ = r.respond(tiny_http::Response::from_string(body).with_status_code(code));
    });
    (format!("http://{at}"), rx)
}

fn sse(events: &[Json]) -> (u16, String) {
    (200, events.iter().map(|e| format!("event: x\ndata: {e}\n\n")).collect())
}

fn claude(address: String) -> Service {
    Service { id: "claude".into(), name: "Claude".into(), kind: Kind::Claude, address, model: "claude-opus-5-6".into(), models: vec![] }
}

fn open_ai(address: String) -> Service {
    Service { id: "openai".into(), name: "ChatGPT".into(), kind: Kind::OpenAi, address: address + "/v1", model: "some-model".into(), models: vec![] }
}

fn claude_tool(args: &[&str]) -> (u16, String) {
    let mut e = vec![
        json!({ "type": "message_start", "message": {} }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "thinking", "thinking": "", "signature": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "signature_delta", "signature": "abc" } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "tool_use", "id": "t1", "name": "switch_cue", "input": {} } }),
    ];
    e.extend(args.iter().map(|a| json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": a } })));
    e.extend([json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" } }), json!({ "type": "message_stop" })]);
    sse(&e)
}

fn claude_says(parts: &[&str], end: &str) -> (u16, String) {
    let mut e = vec![json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } })];
    e.extend(parts.iter().map(|t| json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": t } })));
    e.extend([json!({ "type": "message_delta", "delta": { "stop_reason": end } }), json!({ "type": "message_stop" })]);
    sse(&e)
}

const HALF: &[&str] = &["{\"cue\": \"Ha", "lf\", \"on\": true}"];

#[test]
fn claude_switches_a_cue_after_a_yes() {
    let d = desk();
    let (at, asked) = service(vec![claude_tool(HALF), claude_says(&["The cue ", "is on."], "end_turn"), claude_says(&["Bye"], "end_turn")]);
    d.keys.set("claude", "secret");
    d.chat.send(&claude(at.clone()), "Half, please", "Selected lights: L10");
    let line = d.asks();
    assert!(!d.cue_is_on(), "it has to wait");
    d.chat.answer(line, true, false);
    let lines = d.quiet();
    assert!(d.cue_is_on());
    assert!(matches!(&lines[..], [Line::You(a), Line::Tool { name, step: Step::Done, .. }, Line::Ai(b)] if a == "Half, please" && name == "switch_cue" && b == "The cue is on."), "{lines:?}");

    let (url, headers, first) = asked.recv().unwrap();
    assert_eq!(url, "/v1/messages");
    assert!(headers.contains(&("x-api-key".into(), "secret".into())));
    assert_eq!((&first["model"], &first["stream"]), (&json!("claude-opus-5-6"), &json!(true)));
    assert!(first["messages"][0]["content"].as_str().unwrap().contains("Selected lights: L10"));
    assert!(first["tools"].as_array().unwrap().iter().all(|t| t["input_schema"]["type"] == "object" && t["name"].is_string()));
    let (_, _, second) = asked.recv().unwrap();
    // Thoughts go back untouched, and what went before stays as it was.
    assert_eq!(second["messages"][0], first["messages"][0]);
    assert_eq!(second["messages"][1]["content"][0], json!({ "type": "thinking", "thinking": "", "signature": "abc" }));
    assert_eq!(second["messages"][1]["content"][1]["input"], json!({ "cue": "Half", "on": true }));
    assert_eq!((&second["messages"][2]["content"][0]["tool_use_id"], &second["messages"][2]["content"][0]["is_error"]), (&json!("t1"), &json!(false)));

    d.chat.send(&claude(at), "Thanks", "");
    d.quiet();
    let third = asked.recv().unwrap().2;
    assert_eq!(third["messages"].as_array().unwrap().len(), 5);
    assert_eq!(third["messages"].as_array().unwrap()[..3], second["messages"].as_array().unwrap()[..]);
}

#[test]
fn no_means_no() {
    let d = desk();
    let (at, asked) = service(vec![claude_tool(HALF), claude_says(&["All right."], "end_turn")]);
    d.chat.send(&claude(at), "Half", "");
    d.chat.answer(d.asks(), false, false);
    let lines = d.quiet();
    assert!(!d.cue_is_on());
    assert!(matches!(lines[1], Line::Tool { step: Step::Refused, .. }));
    asked.recv().unwrap();
    let r = &asked.recv().unwrap().2["messages"][2]["content"][0];
    assert_eq!(r["is_error"], true);
    assert!(r["content"].as_str().unwrap().contains("said no"));
}

#[test]
fn asks_as_often_as_chosen() {
    // Never asks, but changes are switched off altogether.
    let d = desk();
    d.chat.set_mode(Mode::Never);
    d.allowed.store(false, Ordering::Relaxed);
    let (at, _asked) = service(vec![claude_tool(HALF), claude_says(&["Oh."], "end_turn"), claude_tool(HALF), claude_says(&["Done."], "end_turn")]);
    d.chat.send(&claude(at.clone()), "Half", "");
    assert!(matches!(&d.quiet()[1], Line::Tool { step: Step::Failed, problem, .. } if problem.contains("switched AI control off")));
    assert!(!d.cue_is_on());
    d.allowed.store(true, Ordering::Relaxed);
    d.chat.set_mode(Mode::Careful);
    d.chat.send(&claude(at), "Half", "");
    d.quiet();
    assert!(d.cue_is_on(), "a cue is not worth a question here");
}

#[test]
fn one_yes_for_the_whole_answer_ends_with_it() {
    let d = desk();
    let (at, _asked) = service(vec![claude_tool(HALF), claude_tool(HALF), claude_says(&["Done."], "end_turn"), claude_tool(HALF), claude_says(&["Done."], "end_turn")]);
    d.chat.send(&claude(at.clone()), "Half", "");
    d.chat.answer(d.asks(), true, true);
    assert_eq!(d.quiet().len(), 4);
    d.chat.send(&claude(at), "Again", "");
    d.asks();
}

#[test]
fn stop_ends_a_question_at_once() {
    let d = desk();
    let (at, asked) = service(vec![claude_tool(HALF), claude_says(&["Yes?"], "end_turn")]);
    d.chat.send(&claude(at.clone()), "Half", "");
    let line = d.asks();
    d.chat.stop();
    assert!(!d.chat.is_busy());
    d.chat.answer(line, true, true);
    std::thread::sleep(Duration::from_millis(50));
    assert!(!d.cue_is_on(), "a late yes does nothing");
    d.chat.send(&claude(at), "Hello", "");
    d.quiet();
    asked.recv().unwrap();
    // The call without a result must not go back.
    let m = asked.recv().unwrap().2["messages"].to_string();
    assert!(!m.contains("tool_use") && m.contains("stopped your last answer"), "{m}");
}

#[test]
fn others_work_too() {
    let d = desk();
    d.keys.set("openai", "secret");
    let piece = |d: Json, end: Json| json!({ "choices": [{ "index": 0, "delta": d, "finish_reason": end }] });
    let (at, asked) = service(vec![
        sse(&[
            piece(json!({ "role": "assistant", "content": "One moment. " }), json!(null)),
            piece(json!({ "tool_calls": [{ "index": 0, "id": "c1", "type": "function", "function": { "name": "switch_cue", "arguments": "" }, "extra_content": { "google": { "thought_signature": "sig" } } }] }), json!(null)),
            piece(json!({ "tool_calls": [{ "index": 0, "function": { "arguments": "{\"cue\":\"Half\"," } }] }), json!(null)),
            piece(json!({ "tool_calls": [{ "index": 0, "function": { "arguments": "\"on\":true}" } }, { "index": 1, "id": "c2", "function": { "name": "get_state", "arguments": "" } }] }), json!(null)),
            piece(json!({}), json!("tool_calls")),
        ]),
        sse(&[piece(json!({ "content": "It is on." }), json!(null)), piece(json!({}), json!("stop"))]),
    ]);
    d.chat.set_mode(Mode::Never);
    d.chat.send(&open_ai(at), "Half", "");
    let lines = d.quiet();
    assert!(d.cue_is_on());
    assert!(matches!(&lines[..], [_, Line::Ai(a), Line::Tool { .. }, Line::Tool { step: Step::Done, .. }, Line::Ai(b)] if a == "One moment. " && b == "It is on."), "{lines:?}");
    let (url, headers, first) = asked.recv().unwrap();
    assert_eq!(url, "/v1/chat/completions");
    assert!(headers.contains(&("authorization".into(), "Bearer secret".into())));
    assert_eq!(first["messages"][0]["role"], "system");
    let m = asked.recv().unwrap().2["messages"].clone();
    assert_eq!(m[2]["tool_calls"][0]["extra_content"]["google"]["thought_signature"], "sig");
    assert_eq!(m[2]["tool_calls"][0]["function"]["arguments"], "{\"cue\":\"Half\",\"on\":true}");
    assert_eq!((&m[3]["role"], &m[3]["tool_call_id"], &m[4]["tool_call_id"]), (&json!("tool"), &json!("c1"), &json!("c2")));
}

#[test]
fn another_service_takes_over_the_words() {
    let d = desk();
    let (one, _a) = service(vec![claude_tool(HALF), claude_says(&["Done."], "end_turn")]);
    d.chat.set_mode(Mode::Never);
    d.chat.send(&claude(one), "Half", "");
    d.quiet();
    let (two, asked) = service(vec![sse(&[json!({ "choices": [{ "delta": { "content": "Hi" }, "finish_reason": "stop" }] })])]);
    d.chat.send(&open_ai(two), "And you?", "");
    d.quiet();
    let m = asked.recv().unwrap().2["messages"].clone();
    let said: Vec<_> = m.as_array().unwrap()[1..].iter().map(|m| (m["role"].as_str().unwrap(), m["content"].as_str().unwrap())).collect();
    assert_eq!(said, [("user", "Half"), ("assistant", "Done."), ("user", "And you?")]);
}

#[test]
fn problems_are_told() {
    let d = desk();
    let bad = (401, json!({ "type": "error", "error": { "type": "authentication_error", "message": "invalid x-api-key" } }).to_string());
    let cut = sse(&[json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "Half an ans" } })]);
    let (at, asked) = service(vec![bad, cut, claude_says(&[], "refusal"), claude_says(&["Hi"], "end_turn")]);
    let said = |text: &str| {
        d.chat.send(&claude(at.clone()), text, "");
        match d.quiet().pop() { Some(Line::Problem(p)) => p, l => panic!("{l:?}") }
    };
    assert!(said("one").contains("did not accept the key"));
    assert!(said("two").contains("connection was lost"));
    assert!(said("three").contains("does not want to answer"));
    d.chat.send(&claude(at.clone()), "four", "");
    assert_eq!(d.quiet().pop(), Some(Line::Ai("Hi".into())));
    let last = asked.iter().take(4).last().unwrap().2["messages"].to_string();
    assert!(!last.contains("three") && last.contains("four"), "{last}");
    // Nobody listens there.
    d.chat.send(&open_ai("http://127.0.0.1:9".into()), "five", "");
    assert!(matches!(d.quiet().pop(), Some(Line::Problem(p)) if p.contains("Is it running on this computer?")));
}

#[test]
fn models_to_choose_from() {
    let list = json!({ "data": [{ "id": "old", "created": 1 }, { "id": "new", "created": 9 }, { "id": "text-embedding-1", "created": 5 }] }).to_string();
    let (at, asked) = service(vec![(200, list), (200, json!({ "data": [{ "id": "claude-opus-5-6" }, { "id": "claude-haiku-5-5" }] }).to_string()), (200, "<html>".into())]);
    assert_eq!(models(&open_ai(at.clone()), None).unwrap(), ["new", "old"]);
    assert_eq!(asked.recv().unwrap().0, "/v1/models");
    assert_eq!(models(&claude(at.clone()), Some("k")).unwrap(), ["claude-opus-5-6", "claude-haiku-5-5"]);
    assert!(models(&open_ai(at), None).unwrap_err().contains("Is the address right?"));
}

fn program() -> Service {
    // Cargo builds it next to the tests.
    let dir = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("examples");
    let file = dir.join(format!("fake_agent{}", std::env::consts::EXE_SUFFIX));
    Service { id: "fake".into(), name: "Fake".into(), kind: Kind::Program, address: format!("test:{}", file.display()), model: String::new(), models: vec![] }
}

#[test]
fn a_program_uses_our_tools() {
    let d = desk();
    d.chat.send(&program(), "Half", "");
    // The program's own question is answered for our tools; ours goes to the operator.
    let line = d.asks();
    assert!(matches!(&d.chat.lines()[line], Line::Tool { name, .. } if name == "switch_cue"));
    assert!(!d.cue_is_on());
    d.chat.answer(line, true, false);
    let lines = d.quiet();
    assert!(d.cue_is_on(), "{lines:?}");
    assert!(matches!(lines.last(), Some(Line::Ai(t)) if t.starts_with("yes: ")), "{lines:?}");

    // Its own tools ask even if nothing else does.
    d.chat.set_mode(Mode::Never);
    d.chat.send(&program(), "Use the shell", "");
    let line = d.asks();
    assert!(matches!(&d.chat.lines()[line], Line::Own { what, .. } if what.starts_with("rm -rf")));
    d.chat.answer(line, false, false);
    assert!(matches!(d.quiet().last(), Some(Line::Ai(t)) if t == "shell no"));

    // It lives on after a stop.
    d.chat.send(&program(), "wait", "");
    d.until("the words", |l| matches!(l.last(), Some(Line::Ai(t)) if t == "Waiting"));
    d.chat.stop();
    std::thread::sleep(Duration::from_millis(400));
    d.chat.send(&program(), "Half", "");
    assert!(matches!(d.quiet().last(), Some(Line::Ai(t)) if t.starts_with("yes: ")));
}

#[test]
fn a_program_that_is_gone() {
    let d = desk();
    let gone = Service { address: String::new(), ..program() };
    d.chat.send(&gone, "Half", "");
    assert!(matches!(d.quiet().last(), Some(Line::Problem(p)) if p.contains("not installed any more")));
}
