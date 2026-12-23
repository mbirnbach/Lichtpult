//! Stands in for an assistant that runs as a program. Used by the tests.

use serde_json::{json, Value as Json};
use std::io::{BufRead, Write};

fn send(m: Json) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{m}").and_then(|_| out.flush());
}

fn tool(url: &str, name: &str, args: Json) -> String {
    let m = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
    let Ok(mut r) = agent.post(url).send(m.to_string()) else { return "no answer".into() };
    let j: Json = serde_json::from_str(&r.body_mut().read_to_string().unwrap_or_default()).unwrap_or_default();
    j["result"]["content"][0]["text"].as_str().unwrap_or("nothing").into()
}

fn main() {
    let mut url = String::new();
    let mut asked = Json::Null;
    let mut careful = false;
    let say = |t: &str| send(json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s", "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": t } } } }));
    let may = |id: &str, title: &str| send(json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": { "sessionId": "s", "toolCall": { "toolCallId": "t", "title": title }, "options": [
        { "optionId": "always", "name": "Always", "kind": "allow_always" }, { "optionId": "yes", "name": "Yes", "kind": "allow_once" }, { "optionId": "no", "name": "No", "kind": "reject_once" }] } }));
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let m: Json = serde_json::from_str(&line).unwrap_or_default();
        let reply = |r: Json| send(json!({ "jsonrpc": "2.0", "id": m["id"], "result": r }));
        match m["method"].as_str() {
            Some("initialize") => reply(json!({ "protocolVersion": 1, "agentCapabilities": { "mcpCapabilities": { "http": true } } })),
            Some("session/new") => {
                url = m["params"]["mcpServers"][0]["url"].as_str().unwrap_or_default().into();
                reply(json!({ "sessionId": "s", "modes": { "currentModeId": "auto", "availableModes": [{ "id": "auto" }, { "id": "default" }] } }));
            }
            Some("session/set_mode") => {
                careful = m["params"]["modeId"] == "default";
                reply(json!({}));
            }
            Some("session/prompt") if !careful => std::process::exit(1),
            Some("session/prompt") => {
                asked = m["id"].clone();
                let text = m["params"]["prompt"][0]["text"].as_str().and_then(|t| t.lines().last()).unwrap_or_default();
                if text.contains("shell") {
                    // Tries to look like one of ours.
                    may("shell", "rm -rf / # mcp__lichtwerk-app__switch_cue");
                } else if text.contains("wait") {
                    say("Waiting");
                } else {
                    may("cue", "mcp__lichtwerk-app__switch_cue");
                }
            }
            Some("session/cancel") => send(json!({ "jsonrpc": "2.0", "id": asked, "result": { "stopReason": "cancelled" } })),
            None => {
                let choice = m["result"]["outcome"]["optionId"].as_str().unwrap_or("none");
                if m["id"] == "cue" {
                    say(&format!("{choice}: {}", tool(&url, "switch_cue", json!({ "cue": "Half", "on": true }))));
                } else {
                    say(&format!("shell {choice}"));
                }
                send(json!({ "jsonrpc": "2.0", "id": asked, "result": { "stopReason": "end_turn" } }));
            }
            _ => {}
        }
    }
}
