//! The AI services someone can connect, and the programs on this computer.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Anthropic's own way to talk.
    Claude,
    /// The way of OpenAI, which most others speak too.
    OpenAi,
    /// A program on this computer that speaks the Agent Client Protocol.
    Program,
}

/// A service as connected. Its key is not in here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Service {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Where requests go. Empty for programs.
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub model: String,
    /// All it has to choose from.
    #[serde(default)]
    pub models: Vec<String>,
}

impl Service {
    /// Nothing leaves the computer.
    pub fn is_here(&self) -> bool {
        self.kind != Kind::Program && host(&self.address).is_some_and(local)
    }
}

/// What can be connected with a few clicks.
pub struct Offer {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    pub address: &'static str,
    /// Where people get a key. None needs none.
    pub key_page: Option<&'static str>,
}

const fn offer(id: &'static str, name: &'static str, kind: Kind, address: &'static str, key_page: Option<&'static str>) -> Offer {
    Offer { id, name, kind, address, key_page }
}

pub const OFFERS: [Offer; 7] = [
    offer("claude", "Claude", Kind::Claude, "https://api.anthropic.com", Some("https://platform.claude.com/settings/keys")),
    offer("openai", "ChatGPT (OpenAI)", Kind::OpenAi, "https://api.openai.com/v1", Some("https://platform.openai.com/api-keys")),
    offer("gemini", "Gemini", Kind::OpenAi, "https://generativelanguage.googleapis.com/v1beta/openai", Some("https://aistudio.google.com/apikey")),
    offer("mistral", "Mistral", Kind::OpenAi, "https://api.mistral.ai/v1", Some("https://console.mistral.ai/api-keys")),
    offer("openrouter", "OpenRouter", Kind::OpenAi, "https://openrouter.ai/api/v1", Some("https://openrouter.ai/settings/keys")),
    offer("ollama", "Ollama", Kind::OpenAi, "http://127.0.0.1:11434/v1", None),
    offer("lmstudio", "LM Studio", Kind::OpenAi, "http://127.0.0.1:1234/v1", None),
];

/// The best to begin with, for services where we know it.
pub fn usual_model(id: &str, models: &[String]) -> String {
    match models {
        [one] => one.clone(),
        _ if id == "claude" => models.iter().find(|m| *m == "claude-opus-5-6").or(models.first()).cloned().unwrap_or_default(),
        _ => String::new(),
    }
}

fn host(address: &str) -> Option<&str> {
    let rest = address.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    Some(if let Some(v6) = host.strip_prefix('[') { v6.split(']').next()? } else { host.split(':').next()? })
}

fn local(host: &str) -> bool {
    host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback())
}

/// Tidies an address someone typed. A key must not travel where others can read it.
pub fn check_address(typed: &str, has_key: bool) -> Result<String, String> {
    let a = typed.trim().trim_end_matches('/').trim_end_matches("/chat/completions").to_string();
    let host = host(&a).filter(|h| !h.is_empty()).ok_or("The address should look like https://example.com/v1")?;
    if a.starts_with("https://") || a.starts_with("http://") && (local(host) || !has_key) {
        Ok(a)
    } else if a.starts_with("http://") {
        Err("With a key, the address has to start with https://, or others could read the key.".into())
    } else {
        Err("The address should look like https://example.com/v1".into())
    }
}

/// An assistant that runs as a program of its own, with its own login.
pub struct Program {
    pub id: &'static str,
    pub name: &'static str,
    commands: &'static [&'static str],
    args: &'static [&'static str],
    /// What installs it.
    pub install: &'static str,
}

pub const PROGRAMS: [Program; 5] = [
    Program { id: "claude-code", name: "Claude Code", commands: &["claude-agent-acp", "claude-code-acp"], args: &[], install: "npm install -g @agentclientprotocol/claude-agent-acp" },
    Program { id: "codex", name: "Codex", commands: &["codex-acp"], args: &[], install: "npm install -g @agentclientprotocol/codex-acp" },
    Program { id: "opencode", name: "OpenCode", commands: &["opencode"], args: &["acp"], install: "npm install -g opencode-ai" },
    Program { id: "copilot", name: "GitHub Copilot", commands: &["copilot"], args: &["--acp"], install: "npm install -g @github/copilot" },
    Program { id: "vibe", name: "Mistral Vibe", commands: &["vibe-acp"], args: &[], install: "uv tool install mistral-vibe" },
];

/// Apps that are not started from a terminal do not know where it finds programs.
pub fn folders() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) {
        all.extend([".local/bin", ".npm-global/bin", ".volta/bin", ".bun/bin", ".opencode/bin", "bin"].map(|d| home.join(d)));
        // Node from nvm has a folder for each version; the newest comes first.
        let mut nodes: Vec<PathBuf> = std::fs::read_dir(home.join(".nvm/versions/node")).into_iter().flatten().flatten().map(|d| d.path()).collect();
        nodes.sort_by_key(|p| std::cmp::Reverse(p.file_name().map(|n| n.to_string_lossy().split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<u32>().ok()).collect::<Vec<_>>())));
        all.extend(nodes.into_iter().map(|p| p.join("bin")));
    }
    if let Some(d) = std::env::var_os("APPDATA") {
        all.push(PathBuf::from(d).join("npm"));
    }
    if cfg!(unix) {
        all.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    }
    all.retain(|d| d.is_absolute());
    all
}

impl Program {
    /// The command that starts it, if it is installed.
    pub fn find(&self) -> Option<Vec<String>> {
        self.find_in(&folders())
    }

    fn find_in(&self, folders: &[PathBuf]) -> Option<Vec<String>> {
        let ends: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
        let file = self.commands.iter().find_map(|c| folders.iter().find_map(|d| ends.iter().map(|e| d.join(format!("{c}{e}"))).find(|f| f.is_file())))?;
        Some([file.to_string_lossy().into_owned()].into_iter().chain(self.args.iter().map(|a| a.to_string())).collect())
    }
}

#[cfg(test)]
#[test]
fn addresses() {
    assert_eq!(check_address(" https://a.example/v1/chat/completions/ ", true).as_deref(), Ok("https://a.example/v1"));
    assert_eq!(check_address("http://localhost:1234/v1/", true).as_deref(), Ok("http://localhost:1234/v1"));
    assert!(check_address("http://a.example/v1", true).is_err());
    assert!(check_address("http://192.168.0.5:11434/v1", false).is_ok());
    // A name that only looks like this computer.
    assert!(check_address("http://localhost@a.example/v1", true).is_err());
    assert!(check_address("http://127.0.0.1.a.example/v1", true).is_err());
    assert!(check_address("a.example", false).is_err());
    assert!(check_address("file:///etc/passwd", false).is_err());
}
