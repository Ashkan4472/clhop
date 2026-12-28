use anyhow::{Result, ensure};
use clap::{Parser, Subcommand};
use claude_acct::store::Store;
use claude_acct::{launch, settings, statusline, tui};
use std::path::PathBuf;

/// Run several Claude accounts side by side, and choose which settings they share.
///
/// `claude-acct <ACCOUNT> [args...]` starts Claude Code with that account; the
/// arguments go to `claude`. Without a command, shows the accounts.
#[derive(Parser)]
#[command(version, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show the accounts, their logins and last known usage
    Status,
    /// Manage accounts and settings in the terminal
    Tui,
    /// Manage accounts and settings in a window
    #[cfg(feature = "gui")]
    Ui,
    /// Add an account, with a new or an existing config folder
    Add {
        name: String,
        /// Config folder [default: ~/.claude-<NAME>]
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Forget an account; its folders are kept
    Remove { name: String },
    /// Rename an account
    Rename { name: String, new: String },
    /// Open Claude Desktop with an account
    Desktop {
        name: String,
        /// Make Desktop's original profile this account's, instead of opening it
        #[arg(long)]
        own_original: bool,
    },
    /// Make a shortcut (app, Start menu or launcher entry) that opens Claude Desktop with an account
    Shortcut { name: String },
    /// List settings: which are shared, and which accounts have their own value
    Settings,
    /// Share a setting (or a group, like `enabledPlugins`) with all accounts
    Share {
        setting: String,
        /// The account whose value to share
        #[arg(long)]
        from: String,
    },
    /// Stop sharing a setting or group; every account keeps its value
    Unshare { setting: String },
    /// Replace an account's own value with the shared one
    UseShared { setting: String, account: String },
    /// Apply the shared settings and skills now (each start does this too)
    Sync,
    /// Show each account's usage here, by adding a status line to Claude Code
    TrackUsage,
    /// The status line that records usage; runs COMMAND with the same input
    Statusline {
        #[arg(last = true, value_name = "COMMAND")]
        command: Vec<String>,
    },
    #[command(external_subcommand)]
    Account(Vec<String>),
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("claude-acct: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let mut store = Store::open()?;
    match cli.command.unwrap_or(Cmd::Status) {
        Cmd::Status => status(&store),
        Cmd::Tui => {
            if let Some(name) = tui::run(&mut store)? {
                start(&mut store, &name, &[])?;
            }
        }
        #[cfg(feature = "gui")]
        Cmd::Ui => claude_acct::ui::run()?,
        Cmd::Add { name, dir } => {
            store.add(&name, dir)?;
            sync(&mut store);
            println!("Added. Run `claude-acct {name}` to start Claude Code and sign in.");
        }
        Cmd::Remove { name } => {
            let dir = store.remove(&name)?;
            println!(
                "Removed {name}. Its login, history and settings are still in {}",
                dir.display()
            );
        }
        Cmd::Rename { name, new } => store.rename(&name, &new)?,
        Cmd::Desktop {
            name,
            own_original: true,
        } => store.own_original_desktop(&name)?,
        Cmd::Desktop { name, .. } => {
            let i = store.index(&name)?;
            sync(&mut store);
            launch::desktop(&store.accounts[i])?;
        }
        Cmd::Shortcut { name } => {
            println!(
                "Made {}",
                launch::shortcut(
                    &store.accounts[store.index(&name)?],
                    &std::env::current_exe()?
                )?
            )
        }
        Cmd::Settings => list_settings(&store)?,
        Cmd::Share { setting, from } => {
            let path = store.find(&setting)?;
            store
                .share(&path, &from)?
                .iter()
                .for_each(|l| println!("{l}"));
        }
        Cmd::Unshare { setting } => store.unshare(&store.find(&setting)?)?,
        Cmd::UseShared { setting, account } => {
            store.use_shared(&account, &store.find(&setting)?)?
        }
        Cmd::Sync => store.sync()?.iter().for_each(|l| println!("{l}")),
        Cmd::TrackUsage => {
            let program = std::env::current_exe()?.display().to_string();
            let others = store.track_usage(&program)?;
            println!("Usage appears after the next reply in Claude Code.");
            for name in others {
                println!(
                    "{name} has its own status line. To track it too, put this before the command in its settings:\n  \"{program}\" statusline -- "
                );
            }
        }
        Cmd::Statusline { command } => statusline::run(&store, &command)?,
        Cmd::Account(args) => {
            ensure!(
                store.index(&args[0]).is_ok(),
                "no command or account \"{}\"; see `claude-acct --help`",
                args[0]
            );
            start(&mut store, &args[0], &args[1..])?;
        }
    }
    Ok(())
}

fn start(store: &mut Store, name: &str, args: &[String]) -> Result<()> {
    sync(store);
    let account = &store.accounts[store.index(name)?];
    Err(launch::code(account, store.is_default(account), args))
}

/// Before a start: problems never block it, and stdout stays Claude's own.
fn sync(store: &mut Store) {
    match store.sync() {
        Ok(log) => log.iter().for_each(|l| eprintln!("{l}")),
        Err(e) => eprintln!("claude-acct: shared settings not applied: {e:#}"),
    }
}

fn status(store: &Store) {
    let width = store
        .accounts
        .iter()
        .map(|a| a.name.len())
        .max()
        .unwrap_or(0);
    for account in &store.accounts {
        let info = store.info(account);
        let login = info.login.as_deref().unwrap_or("not signed in");
        println!("{:width$}  {login}", account.name);
        for (label, window) in [("5h  ", info.five_hour), ("week", info.week)] {
            if let Some(w) = window {
                println!("{:width$}  {label} {w}", "");
            }
        }
    }
}

fn list_settings(store: &Store) -> Result<()> {
    for row in store.rows()? {
        let state = if row.shared.is_some() {
            "shared  "
        } else {
            "separate"
        };
        let show = |v: &Option<_>| v.as_ref().map(|v| settings::display(&row.path, v));
        println!("{state}  {}", row.name());
        if let Some(v) = show(&row.shared) {
            println!("            {v}");
        }
        for (i, account) in store.accounts.iter().enumerate() {
            match show(&row.values[i]) {
                Some(v) if row.shared.is_none() || row.overridden(i) => {
                    println!("            {}: {v}", account.name)
                }
                None if row.shared.is_some() => println!("            {}: not set", account.name),
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn every_command_name_is_reserved() {
        Cli::command().debug_assert();
        for c in Cli::command().get_subcommands() {
            assert!(
                claude_acct::store::RESERVED.contains(&c.get_name()),
                "{}",
                c.get_name()
            );
        }
    }

    #[test]
    fn flags_after_an_account_go_to_claude() {
        let cli = Cli::try_parse_from(["claude-acct", "work", "--resume", "-p", "hi"]).unwrap();
        let Some(Cmd::Account(args)) = cli.command else {
            panic!()
        };
        assert_eq!(args, ["work", "--resume", "-p", "hi"]);
    }
}
