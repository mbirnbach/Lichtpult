//! Talks to an assistant that runs as a program on this computer, over the
//! Agent Client Protocol: one JSON message per line.

use serde_json::{json, Value as Json};
use std::{io::{BufRead, BufReader, Write}, path::Path, process::{Child, ChildStdin, Command, Stdio}, sync::mpsc::{channel, Receiver, RecvTimeoutError}, time::{Duration, Instant}};

/// Under this name the program sees the tools of Lichtwerk. Not "lichtwerk",
/// which people may have in the settings of the program already.
pub const TOOLS: &str = "lichtwerk-app";

pub struct Program {
    child: Child,
    to: ChildStdin,
    from: Receiver<Json>,
    session: String,
    next: u64,
    name: String,
    /// The first message also tells what this is about.
    intro: Option<String>,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What happens while the program answers.
pub trait Listener {
    fn say(&mut self, text: &str);
    /// May the program do this with a tool of its own?
    fn may(&mut self, what: &str) -> bool;
    fn over(&self) -> bool;
}

impl Program {
    pub fn start(name: &str, command: &[String], folder: &Path, tools: &str, intro: &str, over: &dyn Fn() -> bool) -> Result<Program, String> {
        let _ = std::fs::create_dir_all(folder);
        let (file, args) = command.split_first().ok_or("no command")?;
        let mut c = Command::new(file);
        c.args(args).current_dir(folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        // Many are scripts that need to find Node.
        if let Ok(path) = std::env::join_paths(crate::service::folders()) {
            c.env("PATH", path);
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
        let mut child = c.spawn().map_err(|e| format!("{name} does not start: {e}"))?;
        let (Some(to), Some(out)) = (child.stdin.take(), child.stdout.take()) else { return Err(format!("{name} does not start: no pipe")) };
        let (tx, from) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if let Ok(j) = serde_json::from_str(&line) {
                    if tx.send(j).is_err() {
                        break;
                    }
                }
            }
        });
        let mut p = Program { child, to, from, session: String::new(), next: 0, name: name.into(), intro: Some(intro.into()) };
        let mut quiet = Quiet(over);
        let hello = p.request("initialize", json!({
            "protocolVersion": 1,
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
            "clientInfo": { "name": "lichtwerk", "title": "Lichtwerk", "version": env!("CARGO_PKG_VERSION") },
        }), Some(Duration::from_secs(60)), &mut quiet)?;
        if hello["agentCapabilities"]["mcpCapabilities"]["http"] != true {
            return Err(format!("This version of {name} cannot use the tools of Lichtwerk. A newer one may help."));
        }
        let session = p.request("session/new", json!({
            "cwd": folder.to_string_lossy(),
            "mcpServers": [{ "type": "http", "name": TOOLS, "url": tools, "headers": [] }],
            // Claude Code: only our tools, no shell, files or web.
            "_meta": { "claudeCode": { "options": { "tools": [], "strictMcpConfig": true, "allowDangerouslySkipPermissions": false } } },
        }), Some(Duration::from_secs(120)), &mut quiet)?;
        p.session = session["sessionId"].as_str().ok_or_else(|| format!("{name} does not start: no session"))?.into();
        // Some decide by themselves what is harmless. Here the operator does.
        let has = |m: &str| session["modes"]["availableModes"].as_array().is_some_and(|a| a.iter().any(|x| x["id"] == m));
        if let Some(mode) = ["default", "read-only"].into_iter().find(|m| has(m) && session["modes"]["currentModeId"] != *m) {
            let id = p.session.clone();
            p.request("session/set_mode", json!({ "sessionId": id, "modeId": mode }), Some(Duration::from_secs(30)), &mut quiet)?;
        }
        Ok(p)
    }

    fn send(&mut self, m: Json) -> Result<(), String> {
        writeln!(self.to, "{m}").and_then(|_| self.to.flush()).map_err(|_| format!("{} has quit.", self.name))
    }

    /// Err if the program is of no more use.
    fn request(&mut self, method: &str, params: Json, patience: Option<Duration>, l: &mut dyn Listener) -> Result<Json, String> {
        self.next += 1;
        let id = self.next;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let mut until = patience.map(|p| Instant::now() + p);
        let mut stopping = false;
        loop {
            if !stopping && l.over() {
                if self.session.is_empty() {
                    return Err("stopped".into());
                }
                let session = self.session.clone();
                self.send(json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } }))?;
                (stopping, until) = (true, Some(Instant::now() + Duration::from_secs(5)));
            }
            if until.is_some_and(|u| Instant::now() > u) {
                return Err(format!("{} does not answer.", self.name));
            }
            let m = match self.from.recv_timeout(Duration::from_millis(100)) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(format!("{} has quit.", self.name)),
            };
            match m["method"].as_str() {
                None if m["id"] == id => {
                    let Some(e) = m.get("error") else { return Ok(m["result"].clone()) };
                    if e["code"] == -32000 {
                        return Err(format!("{} is not signed in. Start it once in a terminal and sign in there.", self.name));
                    }
                    let more = e["data"]["details"].as_str().or(e["data"]["message"].as_str()).or(e["message"].as_str()).unwrap_or("it cannot answer right now");
                    return Err(format!("{} says: {more}", self.name));
                }
                None => {}
                Some("session/update") => {
                    let u = &m["params"]["update"];
                    if !stopping && u["sessionUpdate"] == "agent_message_chunk" {
                        l.say(u["content"]["text"].as_str().unwrap_or_default());
                    }
                }
                Some("session/request_permission") => {
                    let call = &m["params"]["toolCall"];
                    let title = call["title"].as_str().unwrap_or("?");
                    // Our own tools ask by themselves. Only their full name counts, as
                    // the program could put anything else into the title.
                    let ours = title.strip_prefix(&format!("mcp__{TOOLS}__")).is_some_and(|t| t.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
                    let yes = !stopping && (ours || l.may(title));
                    let want = if yes { "allow_once" } else { "reject_once" };
                    let option = m["params"]["options"].as_array().into_iter().flatten().find(|o| o["kind"] == want).map(|o| o["optionId"].clone());
                    let outcome = option.map_or(json!({ "outcome": "cancelled" }), |o| json!({ "outcome": "selected", "optionId": o }));
                    self.send(json!({ "jsonrpc": "2.0", "id": m["id"], "result": { "outcome": outcome } }))?;
                }
                Some(_) if m.get("id").is_some() => {
                    self.send(json!({ "jsonrpc": "2.0", "id": m["id"], "error": { "code": -32601, "message": "not supported" } }))?;
                }
                Some(_) => {}
            }
        }
    }

    /// Why it ended.
    pub fn ask(&mut self, text: &str, l: &mut dyn Listener) -> Result<String, String> {
        let text = self.intro.take().map_or(text.to_string(), |i| format!("{i}\n\n{text}"));
        let session = self.session.clone();
        let r = self.request("session/prompt", json!({ "sessionId": session, "prompt": [{ "type": "text", "text": text }] }), None, l)?;
        Ok(r["stopReason"].as_str().unwrap_or("end_turn").into())
    }
}

struct Quiet<'a>(&'a dyn Fn() -> bool);

impl Listener for Quiet<'_> {
    fn say(&mut self, _: &str) {}
    fn may(&mut self, _: &str) -> bool { false }
    fn over(&self) -> bool { (self.0)() }
}
