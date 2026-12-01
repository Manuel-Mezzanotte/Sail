//! Telling Claude about Sail, as the connection turns on, and forgetting it
//! as it turns off:
//! - the bridge registered in Claude Code for every folder
//!   (`claude mcp add --scope user sail -- <sail> --mcp`, kept in
//!   `~/.claude.json`), which the Code tab of the Claude app loads too;
//! - Sail's line in `~/.claude/CLAUDE.md`, the user's instruction to browse
//!   with Sail rather than the app's built-in browser;
//! - with its own switch, the bridge in the Claude app's chat too
//!   (`claude_desktop_config.json`), under the same name: the app's Code
//!   tab reads that file as well, and one name keeps it from having Sail
//!   twice.
//!
//! Nothing is done twice: what is already in place is left alone. A trial
//! Sail (`SAIL_DATA_DIR`) writes in files of its own folder and never runs
//! `claude`, so it never touches the real Claude.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::paths;

/// What Claude Code knows about Sail, for the settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// The bridge is registered, with this Sail's program.
    pub registered: bool,
    /// Sail's line is in `CLAUDE.md`.
    pub line: bool,
    /// The bridge is in the Claude app's chat.
    pub chat: bool,
    /// What went wrong last, in the user's words.
    pub problem: Option<String>,
}

/// Where Claude Code keeps its servers and the user's instructions.
struct Places {
    servers: PathBuf,
    instructions: PathBuf,
    /// The Claude app's own settings, with its chat's servers.
    desktop: Option<PathBuf>,
    /// Only in the real Claude: `claude` is run rather than the file
    /// written.
    real: bool,
}

fn places() -> Option<Places> {
    if paths::is_trial() {
        let home = paths::data_subdir("claude-code");
        return Some(Places {
            servers: home.join(".claude.json"),
            instructions: home.join(".claude").join("CLAUDE.md"),
            desktop: Some(home.join("claude_desktop_config.json")),
            real: false,
        });
    }
    let home = platform::claude::claude_home()?;
    Some(Places {
        servers: home.join(".claude.json"),
        instructions: home.join(".claude").join("CLAUDE.md"),
        desktop: platform::claude::claude_desktop_config(),
        real: true,
    })
}

/// How Claude starts the bridge: this program with `--mcp`; a trial's
/// bridge also needs the trial's data folder.
fn bridge_entry() -> Option<Value> {
    let program = platform::claude::bridge_command()?;
    let mut entry = json!({ "type": "stdio", "command": program.to_string_lossy(), "args": ["--mcp"], "env": {} });
    if paths::is_trial() {
        entry["env"] = json!({ "SAIL_DATA_DIR": paths::data_dir().to_string_lossy() });
    }
    Some(entry)
}

/// What is in place now, read from the files.
pub fn status() -> Status {
    let Some(places) = places() else { return Status::default() };
    Status {
        registered: registered(&places.servers),
        line: has_line(&places.instructions),
        chat: places.desktop.as_deref().is_some_and(registered),
        problem: None,
    }
}

fn registered(servers: &Path) -> bool {
    let Some(entry) = bridge_entry() else { return false };
    std::fs::read_to_string(servers)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|config| config.get("mcpServers")?.get(sail_core::mcp::SERVER_NAME).cloned())
        .is_some_and(|sail| sail.get("command") == entry.get("command") && sail.get("args") == entry.get("args"))
}

fn has_line(instructions: &Path) -> bool {
    std::fs::read_to_string(instructions).is_ok_and(|text| sail_core::mcp::has_sail_line(&text))
}

/// Puts Claude Code in step with the connection: registered and with the
/// line when on, without both when off. Slow (it may run `claude`): call it
/// off the main thread.
pub fn follow(on: bool, chat: bool) -> Status {
    let Some(places) = places() else {
        return Status { problem: Some("Cartella di Claude non trovata".into()), ..Status::default() };
    };
    let mut problems = Vec::new();
    if on != registered(&places.servers) {
        let done = if places.real { run_claude(on) } else { edit_servers(&places.servers, on) };
        if let Err(problem) = done {
            problems.push(problem);
        }
    }
    if on != has_line(&places.instructions)
        && let Err(problem) = write_line(&places.instructions, on)
    {
        problems.push(problem);
    }
    // The chat: the app's own file, written by hand as its guide says.
    let chat = on && chat;
    if let Some(desktop) = &places.desktop
        && chat != registered(desktop)
    {
        let done = if desktop.parent().is_some_and(Path::is_dir) {
            edit_servers(desktop, chat)
        } else {
            Err("L'app Claude non è installata".into())
        };
        if let Err(problem) = done {
            problems.push(problem);
        }
    }
    Status {
        registered: registered(&places.servers),
        line: has_line(&places.instructions),
        chat: places.desktop.as_deref().is_some_and(registered),
        problem: (!problems.is_empty()).then(|| problems.join(" · ")),
    }
}

/// `claude mcp add` or `claude mcp remove`, for every folder (`--scope
/// user`). An older registration, with another path, is replaced.
fn run_claude(on: bool) -> Result<(), String> {
    let Some(claude) = platform::claude::claude_cli() else {
        // No `claude` program: the file is written as it would.
        let places = places().ok_or("Cartella di Claude non trovata")?;
        return edit_servers(&places.servers, on);
    };
    let name = sail_core::mcp::SERVER_NAME;
    let removed = Command::new(&claude).args(["mcp", "remove", "--scope", "user", name]).output();
    if !on {
        return match removed {
            Ok(_) => Ok(()),
            Err(error) => Err(format!("claude non parte: {error}")),
        };
    }
    let program = platform::claude::bridge_command().ok_or("Sail non trova il suo programma")?;
    let output = Command::new(&claude)
        .args(["mcp", "add", "--scope", "user", name, "--"])
        .arg(program)
        .arg("--mcp")
        .output()
        .map_err(|error| format!("claude non parte: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let said = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if said.is_empty() { "claude mcp add non è riuscito".into() } else { said })
    }
}

/// Adds or takes away Sail's entry in a `.claude.json` written by hand,
/// keeping the rest. A file that cannot be read stays as it is.
fn edit_servers(servers: &Path, on: bool) -> Result<(), String> {
    let mut config = match std::fs::read_to_string(servers) {
        Ok(text) => serde_json::from_str::<Value>(&text).map_err(|_| "~/.claude.json non si legge: lasciato com'è")?,
        Err(_) => json!({}),
    };
    let Some(object) = config.as_object_mut() else { return Err("~/.claude.json non si legge: lasciato com'è".into()) };
    let servers_map = object.entry("mcpServers").or_insert_with(|| json!({}));
    let Some(servers_map) = servers_map.as_object_mut() else { return Err("mcpServers non è un oggetto".into()) };
    if on {
        let mut entry = bridge_entry().ok_or("Sail non trova il suo programma")?;
        // The Claude app's own file knows no `type`: its servers are programs.
        if servers.file_name().is_some_and(|name| name == "claude_desktop_config.json")
            && let Some(entry) = entry.as_object_mut()
        {
            entry.remove("type");
        }
        servers_map.insert(sail_core::mcp::SERVER_NAME.into(), entry);
    } else {
        servers_map.remove(sail_core::mcp::SERVER_NAME);
    }
    let text = serde_json::to_string_pretty(&config).map_err(|error| error.to_string())?;
    if let Some(folder) = servers.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    // The file keeps who may read it (Claude's is the user's alone).
    let permissions = std::fs::metadata(servers).map(|metadata| metadata.permissions()).ok();
    paths::write_atomically(servers, text.as_bytes()).map_err(|error| error.to_string())?;
    if let Some(permissions) = permissions {
        let _ = std::fs::set_permissions(servers, permissions);
    }
    Ok(())
}

/// Adds or takes away Sail's line in `CLAUDE.md`, leaving the rest.
fn write_line(instructions: &Path, on: bool) -> Result<(), String> {
    let text = std::fs::read_to_string(instructions).unwrap_or_default();
    let written = if on { sail_core::mcp::with_sail_line(&text) } else { sail_core::mcp::without_sail_line(&text) };
    if written == text {
        return Ok(());
    }
    if let Some(folder) = instructions.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    paths::write_atomically(instructions, written.as_bytes()).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for a test, in the temporary folder.
    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("sail-setup-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_bridge_comes_and_goes_and_the_rest_stays() {
        let folder = folder("servers");
        let servers = folder.join(".claude.json");
        std::fs::write(&servers, r#"{"numStartups": 3, "mcpServers": {"other": {"command": "x"}}}"#).unwrap();
        edit_servers(&servers, true).unwrap();
        assert!(registered(&servers));
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&servers).unwrap()).unwrap();
        assert_eq!(config["numStartups"], 3);
        assert_eq!(config["mcpServers"]["other"]["command"], "x");
        assert_eq!(config["mcpServers"]["sail"]["args"], json!(["--mcp"]));
        edit_servers(&servers, false).unwrap();
        assert!(!registered(&servers));
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&servers).unwrap()).unwrap();
        assert_eq!(config["mcpServers"]["other"]["command"], "x");
        std::fs::remove_file(&servers).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn the_claude_apps_file_keeps_its_preferences() {
        let folder = folder("desktop");
        let desktop = folder.join("claude_desktop_config.json");
        std::fs::write(&desktop, r#"{"preferences": {"sidebarMode": "chat"}, "coworkUserFilesPath": "/x"}"#).unwrap();
        edit_servers(&desktop, true).unwrap();
        assert!(registered(&desktop));
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&desktop).unwrap()).unwrap();
        assert_eq!(config["preferences"]["sidebarMode"], "chat");
        assert_eq!(config["coworkUserFilesPath"], "/x");
        assert!(config["mcpServers"]["sail"].get("type").is_none());
        edit_servers(&desktop, false).unwrap();
        assert!(!registered(&desktop));
        std::fs::remove_file(&desktop).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let folder = folder("broken");
        let servers = folder.join(".claude.json");
        std::fs::write(&servers, "{nope").unwrap();
        assert!(edit_servers(&servers, true).is_err());
        assert_eq!(std::fs::read_to_string(&servers).unwrap(), "{nope");
        std::fs::remove_file(&servers).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn sails_line_is_written_and_taken_away() {
        let folder = folder("line");
        let instructions = folder.join(".claude").join("CLAUDE.md");
        write_line(&instructions, true).unwrap();
        assert!(has_line(&instructions));
        write_line(&instructions, true).unwrap();
        let text = std::fs::read_to_string(&instructions).unwrap();
        assert_eq!(text.matches(sail_core::mcp::CLAUDE_MD_START).count(), 1);
        write_line(&instructions, false).unwrap();
        assert!(!has_line(&instructions));
        assert_eq!(std::fs::read_to_string(&instructions).unwrap(), "");
        std::fs::remove_file(&instructions).unwrap();
        std::fs::remove_dir(instructions.parent().unwrap()).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
}
