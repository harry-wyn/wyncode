//! Appends native turns to the Claude Code session file shared with a thread.
//!
//! The Claude JSONL file is the common record: Claude Code appends to it, this module appends to
//! it, and the importer rebuilds a native thread whenever Claude Code has moved it on. Turns are
//! written as plain text because a replayed `tool_use` without its exact pair is rejected upstream.

use super::ledger::SessionImportSourceMapping;
use super::ledger::find_existing_session_import;
use super::ledger::imported_source_for_thread;
use super::ledger::replace_session_import;
use super::ledger::session_content_sha256;
use codex_protocol::ThreadId;
use serde_json::Value as JsonValue;
use serde_json::json;
use sha2::Digest;
use sha2::Sha256;
use std::collections::HashSet;
use std::fs;
use std::fs::OpenOptions;
use std::io;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

const ENTRYPOINT: &str = "wyncode";
const TOOL_ARGUMENTS_MAX_CHARS: usize = 400;

/// Directory name Claude Code uses for a working directory.
pub fn claude_project_slug(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

struct NativeTurnEntry {
    is_user: bool,
    text: String,
    timestamp: String,
    uuid: String,
}

/// Copies turns not yet in the shared file. Returns the shared file when anything was written.
pub fn mirror_thread_to_claude(
    codex_home: &Path,
    claude_home: &Path,
    rollout_path: &Path,
    thread_id: ThreadId,
    cwd: &Path,
    model: &str,
) -> io::Result<Option<PathBuf>> {
    let entries = native_turn_entries(&fs::read_to_string(rollout_path)?, thread_id);
    let target = imported_source_for_thread(codex_home, thread_id)?.unwrap_or_else(|| {
        claude_home
            .join("projects")
            .join(claude_project_slug(cwd))
            .join(format!("{thread_id}.jsonl"))
    });
    let (existing, mut parent) = existing_uuids(&target)?;
    let session_id = target
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| thread_id.to_string());
    let mut batch = String::new();
    for entry in entries {
        if existing.contains(&entry.uuid) {
            continue;
        }
        let record = claude_record(&entry, parent.as_deref(), &session_id, cwd, model);
        batch.push_str(&record.to_string());
        batch.push('\n');
        parent = Some(entry.uuid);
    }
    if batch.is_empty() {
        return Ok(None);
    }

    // A hash that already differs means Claude Code moved on; keep it so the next sync rebuilds.
    let in_sync = !target.exists()
        || match find_existing_session_import(codex_home, &target)? {
            SessionImportSourceMapping::None => true,
            SessionImportSourceMapping::Unique {
                source_content_sha256,
                ..
            } => source_content_sha256 == session_content_sha256(&target)?,
            SessionImportSourceMapping::Ambiguous => false,
        };
    if let Some(parent_dir) = target.parent() {
        fs::create_dir_all(parent_dir)?;
    }
    // One write keeps a concurrently appending Claude Code from splitting a record.
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&target)?
        .write_all(batch.as_bytes())?;
    if in_sync {
        replace_session_import(codex_home, &target, thread_id)?;
    }
    Ok(Some(target))
}

fn native_turn_entries(rollout: &str, thread_id: ThreadId) -> Vec<NativeTurnEntry> {
    let mut entries = Vec::new();
    for (index, line) in rollout.lines().enumerate() {
        let Ok(record) = serde_json::from_str::<JsonValue>(line) else {
            continue;
        };
        let timestamp = record["timestamp"].as_str().unwrap_or_default();
        let payload = &record["payload"];
        let payload_type = payload["type"].as_str().unwrap_or_default();
        // Imported turns carry no `item_completed` records, so only native turns match here.
        let (is_user, text) = match (record["type"].as_str(), payload_type) {
            (Some("event_msg"), "item_completed") => match payload["item"]["type"].as_str() {
                Some("UserMessage") => (true, item_text(&payload["item"])),
                Some("AgentMessage") => (false, item_text(&payload["item"])),
                _ => continue,
            },
            (Some("response_item"), "function_call") => (false, tool_call_text(payload)),
            _ => continue,
        };
        let Some(text) = text.filter(|text| !text.trim().is_empty()) else {
            continue;
        };
        entries.push(NativeTurnEntry {
            is_user,
            text,
            timestamp: timestamp.to_string(),
            uuid: stable_uuid(thread_id, index),
        });
    }
    entries
}

fn item_text(item: &JsonValue) -> Option<String> {
    let parts: Vec<&str> = item["content"]
        .as_array()?
        .iter()
        .filter_map(|part| part["text"].as_str())
        .collect();
    Some(parts.join("\n"))
}

fn tool_call_text(payload: &JsonValue) -> Option<String> {
    let name = payload["name"].as_str()?;
    let arguments: String = payload["arguments"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(TOOL_ARGUMENTS_MAX_CHARS)
        .collect();
    Some(format!("[Tool call: {name} {arguments}]"))
}

/// Derived from the rollout position so repeated mirroring cannot duplicate a turn.
fn stable_uuid(thread_id: ThreadId, index: usize) -> String {
    let hex = format!(
        "{:x}",
        Sha256::digest(format!("{thread_id}:{index}").as_bytes())
    );
    format!(
        "{}-{}-5{}-a{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

fn existing_uuids(path: &Path) -> io::Result<(HashSet<String>, Option<String>)> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err),
    };
    let mut uuids = HashSet::new();
    let mut last = None;
    for line in contents.lines() {
        let Ok(record) = serde_json::from_str::<JsonValue>(line) else {
            continue;
        };
        if let Some(uuid) = record["uuid"].as_str() {
            uuids.insert(uuid.to_string());
            last = Some(uuid.to_string());
        }
    }
    Ok((uuids, last))
}

fn claude_record(
    entry: &NativeTurnEntry,
    parent: Option<&str>,
    session_id: &str,
    cwd: &Path,
    model: &str,
) -> JsonValue {
    let message = if entry.is_user {
        json!({"role": "user", "content": entry.text})
    } else {
        json!({
            "model": model,
            "id": format!("msg_{}", entry.uuid.replace('-', "")),
            "type": "message",
            "role": "assistant",
            "content": [{"type": "text", "text": entry.text}],
            "stop_reason": "end_turn",
            "stop_sequence": null,
            "usage": {"input_tokens": 0, "output_tokens": 0},
        })
    };
    json!({
        "parentUuid": parent,
        "isSidechain": false,
        "type": if entry.is_user { "user" } else { "assistant" },
        "message": message,
        "uuid": entry.uuid,
        "timestamp": entry.timestamp,
        "userType": "external",
        "entrypoint": ENTRYPOINT,
        "cwd": cwd,
        "sessionId": session_id,
        "version": env!("CARGO_PKG_VERSION"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn line(kind: &str, payload: JsonValue) -> String {
        json!({"timestamp": "2026-10-31T10:00:00Z", "type": kind, "payload": payload}).to_string()
    }

    fn completed(item_type: &str, part_type: &str, text: &str) -> String {
        line(
            "event_msg",
            json!({
                "type": "item_completed",
                "item": {"type": item_type, "content": [{"type": part_type, "text": text}]},
            }),
        )
    }

    fn rollout(lines: &[String]) -> String {
        lines.join("\n")
    }

    fn records(path: &Path) -> Vec<JsonValue> {
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn slug_matches_claude_project_directories() {
        assert_eq!(
            claude_project_slug(Path::new("/home/harrywyn/Work/AI-OS")),
            "-home-harrywyn-Work-AI-OS"
        );
    }

    #[test]
    fn mirrors_native_turns_once_and_skips_imported_and_injected_items() {
        let home = TempDir::new().unwrap();
        let (codex_home, claude_home) = (home.path().join("codex"), home.path().join("claude"));
        fs::create_dir_all(&codex_home).unwrap();
        let thread_id = ThreadId::new();
        let rollout_path = home.path().join("rollout.jsonl");
        fs::write(
            &rollout_path,
            rollout(&[
                line(
                    "event_msg",
                    json!({"type": "user_message", "message": "imported legacy record"}),
                ),
                line(
                    "response_item",
                    json!({"type": "message", "role": "user", "content": []}),
                ),
                completed("UserMessage", "text", "hello"),
                line(
                    "response_item",
                    json!({"type": "function_call", "name": "shell", "arguments": "{\"cmd\":\"ls\"}"}),
                ),
                completed("AgentMessage", "Text", "done"),
            ]),
        )
        .unwrap();
        let cwd = Path::new("/work/demo");
        let mirror = || {
            mirror_thread_to_claude(
                &codex_home,
                &claude_home,
                &rollout_path,
                thread_id,
                cwd,
                "model",
            )
            .unwrap()
        };

        let target = mirror().unwrap();
        assert_eq!(mirror(), None);
        assert!(target.ends_with(format!("-work-demo/{thread_id}.jsonl")));
        let written = records(&target);
        let texts: Vec<_> = written
            .iter()
            .map(|record| record["type"].as_str().unwrap())
            .collect();
        assert_eq!(texts, ["user", "assistant", "assistant"]);
        assert_eq!(written[0]["message"]["content"], "hello");
        assert_eq!(written[0]["parentUuid"], JsonValue::Null);
        assert_eq!(written[1]["parentUuid"], written[0]["uuid"]);
        assert_eq!(written[2]["message"]["content"][0]["text"], "done");
    }

    #[test]
    fn external_change_keeps_stale_hash_so_next_sync_rebuilds() {
        let home = TempDir::new().unwrap();
        let (codex_home, claude_home) = (home.path().join("codex"), home.path().join("claude"));
        fs::create_dir_all(&codex_home).unwrap();
        let thread_id = ThreadId::new();
        let rollout_path = home.path().join("rollout.jsonl");
        let mut lines = vec![completed("UserMessage", "text", "first")];
        fs::write(&rollout_path, rollout(&lines)).unwrap();
        let mirror = || {
            mirror_thread_to_claude(
                &codex_home,
                &claude_home,
                &rollout_path,
                thread_id,
                Path::new("/w"),
                "model",
            )
            .unwrap()
        };
        let target = mirror().unwrap();
        let synced = session_content_sha256(&target).unwrap();

        let mut file = OpenOptions::new().append(true).open(&target).unwrap();
        writeln!(file, "{}", json!({"type": "user", "uuid": "from-claude"})).unwrap();
        lines.push(completed("AgentMessage", "Text", "second"));
        fs::write(&rollout_path, rollout(&lines)).unwrap();
        mirror().unwrap();

        let written = records(&target);
        assert_eq!(written[2]["parentUuid"], "from-claude");
        let SessionImportSourceMapping::Unique {
            source_content_sha256,
            ..
        } = find_existing_session_import(&codex_home, &target).unwrap()
        else {
            panic!("expected one ledger record");
        };
        assert_eq!(source_content_sha256, synced);
    }
}
