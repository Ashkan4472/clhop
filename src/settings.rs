//! Which settings are shared: pure functions on JSON, no files.
//!
//! A setting is one leaf of `settings.json`, named by its path. Lists (one hook
//! event, `permissions.allow`) and empty objects count as one value.

use serde_json::{Map, Value};

pub type Settings = Map<String, Value>;
pub type Path = Vec<String>;

pub fn flat(settings: &Settings) -> Vec<(Path, Value)> {
    fn walk(map: &Settings, prefix: &Path, out: &mut Vec<(Path, Value)>) {
        for (key, value) in map {
            let mut path = prefix.clone();
            path.push(key.clone());
            match value {
                Value::Object(inner) if !inner.is_empty() => walk(inner, &path, out),
                _ => out.push((path, value.clone())),
            }
        }
    }
    let mut out = Vec::new();
    walk(settings, &Vec::new(), &mut out);
    out
}

pub fn get<'a>(settings: &'a Settings, path: &[String]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    rest.iter()
        .try_fold(settings.get(first)?, |v, key| v.as_object()?.get(key))
}

/// Sets (or with `None` removes) one setting. False when a parent of the path
/// holds something other than an object; nothing is changed then.
pub fn put(settings: &mut Settings, path: &[String], value: Option<Value>) -> bool {
    match path {
        [] => false,
        [key] => {
            match value {
                Some(v) => settings.insert(key.clone(), v),
                None => settings.shift_remove(key),
            };
            true
        }
        [key, rest @ ..] => {
            if value.is_none() && !settings.contains_key(key) {
                return true;
            }
            let child = settings
                .entry(key.clone())
                .or_insert_with(|| Value::Object(Map::new()));
            match child {
                Value::Object(map) => put(map, rest, value),
                _ => false,
            }
        }
    }
}

/// `mine` with the shared base's changes `old -> new` applied. A value the
/// account changed itself is no longer equal to `old`, so it stays.
pub fn merge(mine: &Settings, old: &Settings, new: &Settings) -> Settings {
    let mut out = mine.clone();
    let mut paths: Vec<Path> = flat(old).into_iter().map(|(p, _)| p).collect();
    for (path, _) in flat(new) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    for path in paths {
        let (was, want) = (get(old, &path), get(new, &path));
        if was != want && get(&out, &path) == was {
            put(&mut out, &path, want.cloned());
        }
    }
    out
}

/// The leaves at or below `prefix`.
pub fn under(settings: &Settings, prefix: &[String]) -> Vec<(Path, Value)> {
    let mut leaves = flat(settings);
    leaves.retain(|(path, _)| path.starts_with(prefix));
    leaves
}

/// Names of the settings that differ, for messages.
pub fn changed(a: &Settings, b: &Settings) -> Vec<String> {
    let mut names = Vec::new();
    for (path, _) in flat(a).into_iter().chain(flat(b)) {
        let name = path.join(".");
        if get(a, &path) != get(b, &path) && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// One-line text for a value. `env` and secret-looking settings are hidden, as
/// they often hold tokens and these end up on shared screens.
pub fn display(path: &[String], value: &Value) -> String {
    const SECRET: [&str; 5] = ["token", "secret", "password", "apikey", "api_key"];
    let secret = path.first().is_some_and(|p| p == "env")
        || path
            .iter()
            .any(|p| SECRET.iter().any(|s| p.to_lowercase().contains(s)));
    match value {
        _ if secret => "••••••".into(),
        Value::String(s) => s.replace('\n', " "),
        Value::Array(a) if a.len() > 1 => format!("[{} entries]", a.len()),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn s(v: Value) -> Settings {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn base_changes_reach_untouched_values_only() {
        let old = s(json!({"a": 1, "e": {"x": 1, "y": 1}}));
        let new = s(json!({"a": 2, "e": {"x": 1}, "n": {"z": 5}}));
        let same = s(json!({"a": 1, "e": {"x": 1, "y": 1}, "own": 9}));
        assert_eq!(
            merge(&same, &old, &new),
            s(json!({"a": 2, "e": {"x": 1}, "own": 9, "n": {"z": 5}}))
        );
        let own = s(json!({"a": 7, "e": {"x": 1, "y": 3}}));
        assert_eq!(
            merge(&own, &old, &new),
            s(json!({"a": 7, "e": {"x": 1, "y": 3}, "n": {"z": 5}}))
        );
    }

    #[test]
    fn a_value_is_never_replaced_by_an_object() {
        let mine = s(json!({"n": "text"}));
        assert_eq!(
            merge(&mine, &s(json!({})), &s(json!({"n": {"z": 5}}))),
            mine
        );
    }

    #[test]
    fn key_order_survives_a_merge() {
        let mine = s(json!({"z": 1, "a": 1, "m": 1}));
        let out = merge(&mine, &s(json!({"a": 1})), &s(json!({"a": 2})));
        assert_eq!(out.keys().collect::<Vec<_>>(), ["z", "a", "m"]);
    }

    #[test]
    fn secrets_are_hidden() {
        let path = |p: &str| p.split('.').map(String::from).collect::<Path>();
        assert_eq!(display(&path("env.FOO"), &json!("x1")), "••••••");
        assert_eq!(display(&path("a.apiKeyHelper"), &json!("x1")), "••••••");
        assert_eq!(display(&path("model"), &json!("opus")), "opus");
    }
}
