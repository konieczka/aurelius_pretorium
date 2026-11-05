//! OpenCode's colours in our terminals. Its default `theme` is a fixed dark palette, so in the light theme it
//! stays dark even though the terminal would answer its background queries. `"system"` derives its colours from
//! the terminal and follows its light/dark appearance (through our mode 2031 reports). We set it only while no
//! theme was ever chosen (none in the global config; a project config still wins), where the theme picker keeps it.

use serde_json::Value;
use std::path::{Path, PathBuf};

use crate::agent_config::{edit_json, json_or_jsonc, parse, read, write_checked, Edit, Format};

/// OpenCode's global config: `opencode.jsonc` if there is one, else `opencode.json`, under the config dir.
fn config(home: &Path) -> PathBuf {
    json_or_jsonc(&home.join(".config/opencode"), "opencode")
}

pub fn follow() {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let _ = follow_in(&config(&home));
}

/// Set the theme to `"system"` in the global config if it has none. No config (not installed, or never run):
/// nothing. Left alone if it doesn't parse: OpenCode's to report.
fn follow_in(config: &Path) -> crate::Res<bool> {
    let text = read(config)?;
    if text.trim().is_empty() {
        return Ok(false);
    }
    if !parse(&text, Format::Jsonc)?.get("theme").is_none_or(Value::is_null) {
        return Ok(false);
    }
    let edit = Edit { key: vec!["theme".into()], value: Some(Value::String("system".into())) };
    write_checked(config, &text, &edit_json(&text, &[edit])?)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_only_where_never_chosen() {
        let dir = std::env::temp_dir().join(format!("pretorium-opencode-theme-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("opencode.jsonc");

        assert!(!follow_in(&config).unwrap(), "not installed: nothing");
        assert!(!config.exists());

        std::fs::write(&config, "{\n  // model for new sessions\n  \"model\": \"anthropic/claude-sonnet-5-5\"\n}\n").unwrap();
        assert!(follow_in(&config).unwrap());
        let text = std::fs::read_to_string(&config).unwrap();
        assert!(text.contains("// model for new sessions"), "comments kept");
        let values = parse(&text, Format::Jsonc).unwrap();
        assert_eq!(values["theme"], "system");
        assert_eq!(values["model"], "anthropic/claude-sonnet-5-5");
        assert!(!follow_in(&config).unwrap(), "already set");

        std::fs::write(&config, r#"{"theme": "opencode"}"#).unwrap();
        assert!(!follow_in(&config).unwrap(), "chosen in the picker");
        assert_eq!(std::fs::read_to_string(&config).unwrap(), r#"{"theme": "opencode"}"#);

        std::fs::write(&config, "{ oops").unwrap();
        assert!(follow_in(&config).is_err(), "not ours to fix");
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "{ oops");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
