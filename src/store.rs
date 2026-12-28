//! The accounts and the shared base on disk.
//!
//! `~/.claude-acct/config.json`    the accounts, the default (`~/.claude`) first
//! `~/.claude-acct/settings.json`  the shared settings
//! `~/.claude-acct/applied.json`   the shared settings as last applied
//! `~/.claude-acct/skills/`        skills linked into every account

use crate::settings::{self, Path as Key, Settings};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Subcommands; an account with such a name could not be started by name.
pub const RESERVED: [&str; 16] = [
    "status",
    "tui",
    "ui",
    "sync",
    "add",
    "remove",
    "rename",
    "desktop",
    "shortcut",
    "settings",
    "share",
    "unshare",
    "use-shared",
    "statusline",
    "track-usage",
    "help",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Account {
    pub name: String,
    /// Claude Code's config folder.
    pub dir: PathBuf,
    /// Claude Desktop's profile folder; `None` is the one Desktop uses by itself.
    #[serde(default)]
    pub desktop: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct Config {
    accounts: Vec<Account>,
}

pub struct Store {
    home: PathBuf,
    root: PathBuf,
    pub accounts: Vec<Account>,
}

/// One setting across the shared base and all accounts (same order as `accounts`).
pub struct Row {
    pub path: Key,
    pub shared: Option<Value>,
    pub values: Vec<Option<Value>>,
}

impl Row {
    pub fn name(&self) -> String {
        self.path.join(".")
    }
    /// The setting is shared, but this account has its own value (or removed it).
    pub fn overridden(&self, account: usize) -> bool {
        self.shared.is_some() && self.values[account] != self.shared
    }
}

pub struct Window {
    pub percent: f64,
    pub resets_at: u64,
}

pub struct Info {
    /// Email and plan, when signed in.
    pub login: Option<String>,
    pub five_hour: Option<Window>,
    pub week: Option<Window>,
}

impl Store {
    pub fn open() -> Result<Self> {
        Self::at(std::env::home_dir().context("no home folder")?)
    }

    pub fn at(home: PathBuf) -> Result<Self> {
        let root = home.join(".claude-acct");
        let mut store = Store {
            home,
            root,
            accounts: Vec::new(),
        };
        store.reload()?;
        Ok(store)
    }

    fn reload(&mut self) -> Result<()> {
        let file = self.root.join("config.json");
        self.accounts = match fs::read(&file) {
            Ok(raw) => {
                serde_json::from_slice::<Config>(&raw)
                    .with_context(|| format!("cannot read {}", file.display()))?
                    .accounts
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", file.display())),
        };
        // ~/.claude is what plain `claude` uses, so it is always there and first.
        let default = self.home.join(".claude");
        let account = match self.accounts.iter().position(|a| a.dir == default) {
            Some(i) => self.accounts.remove(i),
            None => Account {
                name: "default".into(),
                dir: default,
                desktop: None,
            },
        };
        self.accounts.insert(0, account);
        Ok(())
    }

    /// Serializes changes between processes, and starts from what is on disk now.
    fn lock(&mut self) -> Result<File> {
        create_private_dir(&self.root)?;
        fs::create_dir_all(self.root.join("skills"))?;
        let file = File::create(self.root.join(".lock"))?;
        file.lock()?;
        self.reload()?;
        Ok(file)
    }

    fn save_config(&self) -> Result<()> {
        let config = Config {
            accounts: self.accounts.clone(),
        };
        write_json(&self.root.join("config.json"), &config)
    }

    pub fn is_default(&self, account: &Account) -> bool {
        account.dir == self.home.join(".claude")
    }

    pub fn index(&self, name: &str) -> Result<usize> {
        self.accounts
            .iter()
            .position(|a| a.name == name)
            .with_context(|| {
                let names: Vec<_> = self.accounts.iter().map(|a| a.name.as_str()).collect();
                format!("no account \"{name}\" (accounts: {})", names.join(", "))
            })
    }

    fn check_name(&self, name: &str) -> Result<()> {
        ensure!(
            name.starts_with(|c: char| c.is_ascii_alphanumeric())
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "a name can have letters, digits, - and _, and starts with a letter or digit"
        );
        ensure!(
            !RESERVED.contains(&name),
            "\"{name}\" is a command of claude-acct"
        );
        ensure!(
            self.index(name).is_err(),
            "there is already an account \"{name}\""
        );
        Ok(())
    }

    fn desktop_dir(&self, name: &str) -> PathBuf {
        let (first, rest) = name.split_at(1);
        let base = if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else if cfg!(windows) {
            "AppData/Roaming"
        } else {
            ".config"
        };
        self.home
            .join(base)
            .join(format!("Claude-{}{rest}", first.to_uppercase()))
    }

    /// Registers an account. An existing config folder is adopted as it is, plus
    /// the shared settings it has no value for.
    pub fn add(&mut self, name: &str, dir: Option<PathBuf>) -> Result<()> {
        let _lock = self.lock()?;
        self.check_name(name)?;
        let dir = std::path::absolute(dir.unwrap_or(self.home.join(format!(".claude-{name}"))))?;
        let real = |p: &Path| p.canonicalize().unwrap_or(p.to_path_buf());
        if let Some(a) = self.accounts.iter().find(|a| real(&a.dir) == real(&dir)) {
            bail!("{} already belongs to \"{}\"", dir.display(), a.name);
        }
        create_private_dir(&dir)?;
        let file = dir.join("settings.json");
        let mine = read_settings(&file)?;
        // Only what was applied before; a pending change comes with the next sync.
        let seeded = settings::merge(&mine, &Settings::new(), &self.applied()?);
        if seeded != mine {
            write_json(&file, &seeded)?;
        }
        let desktop = Some(self.desktop_dir(name));
        self.accounts.push(Account {
            name: name.into(),
            dir,
            desktop,
        });
        self.save_config()
    }

    /// Forgets an account; its folders stay. Returns the config folder.
    pub fn remove(&mut self, name: &str) -> Result<PathBuf> {
        let _lock = self.lock()?;
        let i = self.index(name)?;
        ensure!(
            i != 0,
            "\"{name}\" is the default account (~/.claude) and always stays"
        );
        let gone = self.accounts.remove(i);
        if gone.desktop.is_none() {
            self.accounts[0].desktop = None;
        }
        self.save_config()?;
        Ok(gone.dir)
    }

    pub fn rename(&mut self, name: &str, new: &str) -> Result<()> {
        let _lock = self.lock()?;
        let i = self.index(name)?;
        self.check_name(new)?;
        self.accounts[i].name = new.into();
        self.save_config()
    }

    /// Gives Desktop's original profile to this account; its owner gets a new one.
    pub fn own_original_desktop(&mut self, name: &str) -> Result<()> {
        let _lock = self.lock()?;
        let i = self.index(name)?;
        for j in 0..self.accounts.len() {
            if j != i && self.accounts[j].desktop.is_none() {
                self.accounts[j].desktop = Some(self.desktop_dir(&self.accounts[j].name));
            }
        }
        self.accounts[i].desktop = None;
        self.save_config()
    }

    fn base(&self) -> Result<Settings> {
        read_settings(&self.root.join("settings.json"))
    }

    fn applied(&self) -> Result<Settings> {
        read_settings(&self.root.join("applied.json"))
    }

    fn account_settings(&self) -> Result<Vec<Settings>> {
        let read = |a: &Account| read_settings(&a.dir.join("settings.json"));
        self.accounts.iter().map(read).collect()
    }

    /// Applies the shared base to every account. Returns what it did.
    pub fn sync(&mut self) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        self.apply()
    }

    fn apply(&self) -> Result<Vec<String>> {
        // Read everything first: one broken file must not leave a half-done sync.
        let (base, old) = (self.base()?, self.applied()?);
        let all = self.account_settings()?;
        let mut log = Vec::new();
        for (account, mine) in self.accounts.iter().zip(&all) {
            if !account.dir.is_dir() && !self.is_default(account) {
                log.push(format!(
                    "{}: skipped, {} is missing",
                    account.name,
                    account.dir.display()
                ));
                continue;
            }
            let new = settings::merge(mine, &old, &base);
            if new != *mine {
                fs::create_dir_all(&account.dir)?;
                write_json(&account.dir.join("settings.json"), &new)?;
                let names = settings::changed(mine, &new).join(", ");
                log.push(format!("{}: updated {names}", account.name));
            }
            self.link_skills(account, &mut log)?;
        }
        if old != base {
            write_json(&self.root.join("applied.json"), &base)?;
        }
        Ok(log)
    }

    fn link_skills(&self, account: &Account, log: &mut Vec<String>) -> Result<()> {
        let (from, to) = (self.root.join("skills"), account.dir.join("skills"));
        // Links to shared skills that were taken away.
        for entry in fs::read_dir(&to).into_iter().flatten() {
            let link = entry?.path();
            if link_target(&link).is_some_and(|t| t.starts_with(&from)) && !link.exists() {
                remove_link(&link)?;
            }
        }
        for entry in fs::read_dir(&from).into_iter().flatten() {
            let (name, skill) = entry.map(|e| (e.file_name(), e.path()))?;
            let link = to.join(&name);
            let hidden = name.to_string_lossy().starts_with('.');
            if hidden || !skill.is_dir() || link.symlink_metadata().is_ok() {
                continue;
            }
            fs::create_dir_all(&to)?;
            link_dir(&skill, &link).with_context(|| format!("cannot link {}", link.display()))?;
            log.push(format!(
                "{}: added skill {}",
                account.name,
                name.to_string_lossy()
            ));
        }
        Ok(())
    }

    /// Shares the settings at or below `prefix` with this account's values.
    /// Accounts with another value of their own keep it.
    pub fn share(&mut self, prefix: &[String], from: &str) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        let from = &self.accounts[self.index(from)?];
        let leaves = settings::under(&read_settings(&from.dir.join("settings.json"))?, prefix);
        ensure!(
            !leaves.is_empty(),
            "{} has no setting {}",
            from.name,
            prefix.join(".")
        );
        self.apply()?; // hand edits of the base go out before this change
        let mut base = self.base()?;
        for (path, value) in leaves {
            ensure!(
                settings::put(&mut base, &path, Some(value)),
                "cannot share {}: part of it is shared as another kind of value",
                path.join(".")
            );
        }
        write_json(&self.root.join("settings.json"), &base)?;
        self.apply()
    }

    /// Stops sharing; every account keeps the value it has now.
    pub fn unshare(&mut self, prefix: &[String]) -> Result<()> {
        let _lock = self.lock()?;
        self.apply()?;
        let mut base = self.base()?;
        let leaves = settings::under(&base, prefix);
        ensure!(!leaves.is_empty(), "{} is not shared", prefix.join("."));
        for (path, _) in leaves {
            settings::put(&mut base, &path, None);
        }
        // applied.json first: a crash in between then re-adds the settings
        // instead of deleting them from the accounts.
        write_json(&self.root.join("applied.json"), &base)?;
        write_json(&self.root.join("settings.json"), &base)
    }

    /// Replaces this account's own values at or below `prefix` with the shared ones.
    pub fn use_shared(&mut self, name: &str, prefix: &[String]) -> Result<()> {
        let _lock = self.lock()?;
        self.apply()?;
        let leaves = settings::under(&self.base()?, prefix);
        ensure!(!leaves.is_empty(), "{} is not shared", prefix.join("."));
        let file = self.accounts[self.index(name)?].dir.join("settings.json");
        let mut mine = read_settings(&file)?;
        for (path, value) in leaves {
            ensure!(
                settings::put(&mut mine, &path, Some(value)),
                "{name} has another kind of value above {}; edit {}",
                path.join("."),
                file.display()
            );
        }
        write_json(&file, &mine)
    }

    pub fn rows(&self) -> Result<Vec<Row>> {
        let (base, all) = (self.base()?, self.account_settings()?);
        let mut paths: Vec<Key> = std::iter::once(&base)
            .chain(&all)
            .flat_map(|s| settings::flat(s).into_iter().map(|(p, _)| p))
            .collect();
        paths.sort();
        paths.dedup();
        let row = |path: Key| Row {
            shared: settings::get(&base, &path).cloned(),
            values: all
                .iter()
                .map(|s| settings::get(s, &path).cloned())
                .collect(),
            path,
        };
        Ok(paths.into_iter().map(row).collect())
    }

    /// Finds the path for a dotted name or group; plugin names can hold dots.
    pub fn find(&self, name: &str) -> Result<Key> {
        for row in self.rows()? {
            for n in 1..=row.path.len() {
                if row.path[..n].join(".") == name {
                    return Ok(row.path[..n].to_vec());
                }
            }
        }
        bail!("no setting \"{name}\"; `claude-acct settings` lists them")
    }

    /// A folder as people write it, with `~` for the home folder.
    pub fn tilde(&self, dir: &Path) -> String {
        match dir.strip_prefix(&self.home) {
            Ok(rest) => Path::new("~").join(rest).display().to_string(),
            Err(_) => dir.display().to_string(),
        }
    }

    /// For files that are needed only for a moment.
    pub fn scratch(&self) -> PathBuf {
        self.root.join("run")
    }

    /// Where `claude-acct statusline` keeps the usage of a config folder.
    pub fn usage_file(&self, dir: &Path) -> PathBuf {
        let name = dir
            .to_string_lossy()
            .replace(|c: char| !c.is_alphanumeric(), "-");
        self.root.join("usage").join(format!("{name}.json"))
    }

    /// Makes `program` the status line of accounts that have none. Returns the
    /// names of those that have another one.
    pub fn track_usage(&mut self, program: &str) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        self.apply()?;
        let all = self.account_settings()?;
        let mut others = Vec::new();
        for (account, mut mine) in self.accounts.iter().zip(all) {
            match mine.get("statusLine") {
                Some(line) if line.to_string().contains("claude-acct") => {}
                Some(_) => others.push(account.name.clone()),
                None => {
                    let command = format!("\"{program}\" statusline");
                    mine.insert(
                        "statusLine".into(),
                        serde_json::json!({"type": "command", "command": command}),
                    );
                    fs::create_dir_all(&account.dir)?;
                    write_json(&account.dir.join("settings.json"), &mine)?;
                }
            }
        }
        Ok(others)
    }

    /// For display only, so anything unreadable is just absent.
    pub fn info(&self, account: &Account) -> Info {
        let read =
            |p: PathBuf| -> Option<Value> { serde_json::from_slice(&fs::read(p).ok()?).ok() };
        let state = match self.is_default(account) {
            true => self.home.join(".claude.json"),
            false => account.dir.join(".claude.json"),
        };
        let login = read(state).and_then(|v| {
            let who = v.get("oauthAccount")?;
            let email = who.get("emailAddress")?.as_str()?;
            let plan = who
                .get("organizationType")
                .and_then(Value::as_str)
                .unwrap_or("");
            Some(match plan.strip_prefix("claude_").unwrap_or(plan) {
                "" => email.to_string(),
                plan => format!("{email} ({plan})"),
            })
        });
        let usage = read(self.usage_file(&account.dir));
        let now = now();
        let window = |key: &str| {
            let w = usage.as_ref()?.get(key)?;
            let resets_at = w.get("resets_at")?.as_f64()? as u64;
            let percent = w.get("used_percentage")?.as_f64()?;
            (resets_at > now).then_some(Window { percent, resets_at })
        };
        Info {
            login,
            five_hour: window("five_hour"),
            week: window("seven_day"),
        }
    }
}

impl Window {
    /// Time to the reset, like `4h 10m`.
    pub fn left(&self) -> String {
        let minutes = self.resets_at.saturating_sub(now()) / 60;
        match (minutes / 1440, minutes / 60 % 24, minutes % 60) {
            (0, 0, m) => format!("{m}m"),
            (0, h, m) => format!("{h}h {m}m"),
            (d, h, _) => format!("{d}d {h}h"),
        }
    }
}

impl std::fmt::Display for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:.0}%, resets in {}", self.percent, self.left())
    }
}

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(dir)
}

// Windows allows symbolic links to administrators only; junctions need no rights.

fn link_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return junction::create(target, link);
}

fn link_target(link: &Path) -> Option<PathBuf> {
    #[cfg(unix)]
    return fs::read_link(link).ok();
    #[cfg(windows)]
    return junction::get_target(link).ok();
}

fn remove_link(link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return fs::remove_file(link);
    #[cfg(windows)]
    return fs::remove_dir(link);
}

fn read_settings(file: &Path) -> Result<Settings> {
    match fs::read(file) {
        Ok(raw) => serde_json::from_slice(&raw)
            .with_context(|| format!("{} is not a valid JSON object", file.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Settings::new()),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", file.display())),
    }
}

/// Replaces the file in one step, following a link, readable by the user only.
pub fn write_json(file: &Path, value: &impl Serialize) -> Result<()> {
    let file = file.canonicalize().unwrap_or(file.to_path_buf());
    let tmp = file.with_extension(format!("tmp{}", std::process::id()));
    let mut raw = serde_json::to_vec_pretty(value)?;
    raw.push(b'\n');
    let write = || -> std::io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut out = options.open(&tmp)?;
        out.write_all(&raw)?;
        out.sync_all()?;
        fs::rename(&tmp, &file)
    };
    write().with_context(|| format!("cannot write {}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn key(s: &str) -> Key {
        s.split('.').map(String::from).collect()
    }

    /// Default account plus "work", each with some settings.
    fn setup() -> (tempfile::TempDir, Store) {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        for (dir, s) in [
            (
                ".claude",
                json!({"theme": "light", "model": "opus", "env": {"A": "1"}}),
            ),
            (".claude-work", json!({"theme": "dark"})),
        ] {
            fs::create_dir(home.join(dir)).unwrap();
            fs::write(home.join(dir).join("settings.json"), s.to_string()).unwrap();
        }
        let mut store = Store::at(home).unwrap();
        store.add("work", None).unwrap();
        (tmp, store)
    }

    fn values(store: &Store, name: &str) -> (Option<Value>, Vec<Option<Value>>) {
        let row = store
            .rows()
            .unwrap()
            .into_iter()
            .find(|r| r.name() == name)
            .unwrap();
        (row.shared, row.values)
    }

    #[test]
    fn default_is_always_first_and_stays() {
        let (tmp, mut store) = setup();
        assert_eq!(store.accounts[0].dir, tmp.path().join(".claude"));
        assert!(store.remove("default").is_err());
        store.rename("default", "personal").unwrap();
        let store = Store::at(tmp.path().into()).unwrap();
        let names: Vec<_> = store.accounts.iter().map(|a| &a.name).collect();
        assert_eq!(names, ["personal", "work"]);
    }

    #[test]
    fn share_fills_gaps_and_keeps_own_values() {
        let (_tmp, mut store) = setup();
        store.share(&key("model"), "default").unwrap();
        store.share(&key("theme"), "default").unwrap();
        let v = |s: &str| Some(json!(s));
        assert_eq!(
            values(&store, "model"),
            (v("opus"), vec![v("opus"), v("opus")])
        );
        assert_eq!(
            values(&store, "theme"),
            (v("light"), vec![v("light"), v("dark")])
        );
        store.use_shared("work", &key("theme")).unwrap();
        assert_eq!(values(&store, "theme").1, [v("light"), v("light")]);
        // Sharing a new value moves everyone who followed the old one.
        fs::write(
            store.accounts[1].dir.join("settings.json"),
            r#"{"model":"opus","theme":"blue"}"#,
        )
        .unwrap();
        store.share(&key("theme"), "work").unwrap();
        assert_eq!(values(&store, "theme").1, [v("blue"), v("blue")]);
    }

    #[test]
    fn unshare_keeps_values_even_after_sync() {
        let (_tmp, mut store) = setup();
        store.share(&key("env"), "default").unwrap();
        store.unshare(&key("env.A")).unwrap();
        store.sync().unwrap();
        assert_eq!(values(&store, "env.A"), (None, vec![Some(json!("1")); 2]));
        assert!(store.unshare(&key("env.A")).is_err());
    }

    #[test]
    fn hand_edits_of_the_base_go_out_on_sync() {
        let (_tmp, mut store) = setup();
        store.share(&key("model"), "default").unwrap();
        fs::write(store.root.join("settings.json"), r#"{"voice": true}"#).unwrap();
        store.sync().unwrap();
        assert_eq!(values(&store, "voice").1, vec![Some(json!(true)); 2]);
        assert!(store.rows().unwrap().iter().all(|r| r.name() != "model"));
        assert!(store.sync().unwrap().is_empty());
    }

    #[test]
    fn new_account_starts_with_the_shared_settings() {
        let (_tmp, mut store) = setup();
        store.share(&key("model"), "default").unwrap();
        store.add("client", None).unwrap();
        assert_eq!(values(&store, "model").1[2], Some(json!("opus")));
        assert_eq!(values(&store, "theme").1[2], None);
        store.remove("client").unwrap();
        assert!(store.home.join(".claude-client/settings.json").exists());
    }

    #[test]
    fn broken_file_changes_nothing() {
        let (_tmp, mut store) = setup();
        let work = store.accounts[1].dir.join("settings.json");
        fs::write(&work, "{ oops").unwrap();
        fs::write(store.root.join("settings.json"), r#"{"voice": true}"#).unwrap();
        assert!(store.sync().is_err());
        assert_eq!(fs::read_to_string(&work).unwrap(), "{ oops");
        assert!(
            !fs::read_to_string(store.accounts[0].dir.join("settings.json"))
                .unwrap()
                .contains("voice")
        );
    }

    #[test]
    fn names_and_folders_are_checked() {
        let (tmp, mut store) = setup();
        for bad in ["", "-x", "a b", "a/b", "share", "work"] {
            assert!(store.add(bad, None).is_err(), "{bad}");
        }
        assert!(
            store
                .add("other", Some(tmp.path().join(".claude")))
                .is_err()
        );
    }

    #[test]
    fn original_desktop_profile_has_one_owner() {
        let (_tmp, mut store) = setup();
        store.own_original_desktop("work").unwrap();
        assert!(store.accounts[1].desktop.is_none());
        assert!(
            store.accounts[0]
                .desktop
                .as_ref()
                .unwrap()
                .ends_with("Claude-Default")
        );
        store.remove("work").unwrap();
        assert!(store.accounts[0].desktop.is_none());
    }

    #[test]
    fn usage_tracking_leaves_other_status_lines_alone() {
        let (_tmp, mut store) = setup();
        let work = store.accounts[1].dir.join("settings.json");
        fs::write(&work, r#"{"statusLine": {"command": "mine"}}"#).unwrap();
        assert_eq!(store.track_usage("/bin/claude-acct").unwrap(), ["work"]);
        assert!(fs::read_to_string(&work).unwrap().contains("mine"));
        assert!(values(&store, "statusLine.command").1[0].is_some());
        assert_eq!(store.track_usage("/bin/claude-acct").unwrap(), ["work"]);
    }

    #[test]
    fn shared_skills_are_linked_and_cleaned_up() {
        let (_tmp, mut store) = setup();
        let shared = store.root.join("skills/demo");
        fs::create_dir_all(&shared).unwrap();
        store.sync().unwrap();
        let link = store.accounts[1].dir.join("skills/demo");
        assert!(link.is_dir());
        fs::remove_dir(&shared).unwrap();
        store.sync().unwrap();
        assert!(link.symlink_metadata().is_err());
    }
}
