//! Usage tracking. Claude Code gives every status line command the usage numbers
//! of the account; `claude-acct statusline` keeps them, and calls no API.

use crate::launch::command;
use crate::store::{Store, write_json};
use anyhow::{Context, Result};
use serde_json::{Map, Value, json};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Stdio;

const WINDOWS: [(&str, u64); 2] = [("five_hour", 5 * 3600), ("seven_day", 7 * 86400)];

/// Newest unexpired reading per window; usage only grows within a window. An
/// idle session repeats old numbers, so its reading must not win.
fn newest(live: &Value, saved: &Value, now: u64) -> Map<String, Value> {
    let mut out = Map::new();
    for (name, _) in WINDOWS {
        let reading = |source: &Value| {
            let window = source.get(name)?;
            let used = window.get("used_percentage")?.as_f64()?;
            let reset = window.get("resets_at")?.as_f64()?;
            (reset > now as f64).then_some((reset, used))
        };
        // Compared by minute, as the reset time can be off by a second.
        let rank = |(reset, used): &(f64, f64)| ((reset / 60.0).floor(), *used);
        let best = [reading(live), reading(saved)]
            .into_iter()
            .flatten()
            .max_by(|a, b| {
                rank(a)
                    .partial_cmp(&rank(b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        if let Some((reset, used)) = best {
            out.insert(
                name.into(),
                json!({"used_percentage": used, "resets_at": reset as u64}),
            );
        }
    }
    out
}

/// Saves the numbers in `input` and fills in missing ones, so that a wrapped
/// status line has no reason to ask an API for them.
fn record(
    store: &Store,
    dir: &std::path::Path,
    input: &mut Value,
    now: u64,
) -> Result<Map<String, Value>> {
    let file = store.usage_file(dir);
    let saved: Value = std::fs::read(&file)
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default();
    let live = input.get("rate_limits").cloned().unwrap_or_default();
    let known = newest(&live, &saved, now);
    if Value::Object(known.clone()) != saved {
        std::fs::create_dir_all(file.parent().context("no usage folder")?)?;
        write_json(&file, &known)?;
    }
    let mut limits = live.as_object().cloned().unwrap_or_default();
    for (name, seconds) in WINDOWS {
        let unused = || json!({"used_percentage": 0, "resets_at": now + seconds});
        limits.insert(name.into(), known.get(name).cloned().unwrap_or_else(unused));
    }
    if let Some(input) = input.as_object_mut() {
        input.insert("rate_limits".into(), limits.into());
    }
    Ok(known)
}

/// Runs `wrapped` with the completed input, or prints a line of its own.
pub fn run(store: &Store, wrapped: &[String]) -> Result<()> {
    let mut raw = Vec::new();
    std::io::stdin().read_to_end(&mut raw)?;
    let mut input: Value = serde_json::from_slice(&raw).unwrap_or_default();
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|d| !d.is_empty())
        .map_or_else(|| store.accounts[0].dir.clone(), PathBuf::from);
    let known = match record(store, &dir, &mut input, crate::store::now()) {
        Ok(known) => {
            raw = serde_json::to_vec(&input)?;
            known
        }
        // The status line matters more than the numbers.
        Err(e) => {
            eprintln!("claude-acct: usage not saved: {e:#}");
            Map::new()
        }
    };
    let Some((program, args)) = wrapped.split_first() else {
        let name = store
            .accounts
            .iter()
            .find(|a| a.dir == dir)
            .map(|a| a.name.clone());
        let model = input.pointer("/model/display_name").and_then(Value::as_str);
        let used = |key: &str, label: &str| {
            let percent = known.get(key)?.get("used_percentage")?.as_f64()?;
            Some(format!("{label} {percent:.0}%"))
        };
        let parts = [
            name,
            model.map(String::from),
            used("five_hour", "5h"),
            used("seven_day", "week"),
        ];
        println!(
            "{}",
            parts.into_iter().flatten().collect::<Vec<_>>().join("  ")
        );
        return Ok(());
    };
    let mut child = command(program);
    child.args(args);
    // Replaces this process: some status lines find the terminal through their parent.
    #[cfg(unix)]
    {
        use std::io::Seek;
        use std::os::unix::process::CommandExt;
        let path = store
            .usage_file(&dir)
            .with_extension(format!("in{}", std::process::id()));
        let mut file = std::fs::File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        std::fs::remove_file(&path)?;
        file.write_all(&raw)?;
        file.rewind()?;
        Err(child.stdin(Stdio::from(file)).exec()).with_context(|| format!("cannot run {program}"))
    }
    #[cfg(not(unix))]
    {
        let mut child = child
            .stdin(Stdio::piped())
            .spawn()
            .with_context(|| format!("cannot run {program}"))?;
        // A program that does not read its input is no problem.
        let _ = child.stdin.take().context("no input")?.write_all(&raw);
        std::process::exit(child.wait()?.code().unwrap_or(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_reading_wins() {
        let w = |used: u64, reset: u64| json!({"five_hour": {"used_percentage": used, "resets_at": reset}});
        let used = |live, saved| {
            newest(&live, &saved, 100)
                .get("five_hour")
                .map(|w| w["used_percentage"].clone())
        };
        assert_eq!(used(json!({}), w(35, 200)), Some(json!(35.0)));
        assert_eq!(used(w(10, 200), w(35, 201)), Some(json!(35.0)));
        assert_eq!(used(w(1, 900), w(35, 200)), Some(json!(1.0)));
        assert_eq!(used(w(35, 50), json!(null)), None);
        assert_eq!(used(json!({"five_hour": null}), json!("junk")), None);
    }

    #[test]
    fn a_new_session_gets_the_saved_numbers() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::at(tmp.path().into()).unwrap();
        let dir = &store.accounts[0].dir;
        let mut first =
            json!({"rate_limits": {"five_hour": {"used_percentage": 42, "resets_at": 5000}}});
        record(&store, dir, &mut first, 100).unwrap();
        let mut second = json!({"model": {}});
        record(&store, dir, &mut second, 200).unwrap();
        assert_eq!(second["rate_limits"]["five_hour"]["used_percentage"], 42.0);
        assert_eq!(second["rate_limits"]["seven_day"]["used_percentage"], 0);
        // Another account has its own numbers.
        assert_ne!(
            store.usage_file(dir),
            store.usage_file(&tmp.path().join(".claude-work"))
        );
    }
}
