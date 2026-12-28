//! Starting Claude Code and Claude Desktop for an account, per platform.

use crate::store::Account;
use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const NO_CLAUDE: &str = "cannot start `claude`; is Claude Code installed?";

/// A program by name. On Windows many tools are `.cmd` files, which have to be
/// named in full.
pub fn command(name: &str) -> Command {
    if cfg!(windows) && !Path::new(name).is_absolute() && Path::new(name).extension().is_none() {
        let path = std::env::var_os("PATH").unwrap_or_default();
        for dir in std::env::split_paths(&path) {
            // Claude Desktop puts a `Claude.exe` here, which is not Claude Code.
            if dir.ends_with("Microsoft/WindowsApps") {
                continue;
            }
            for file in [format!("{name}.exe"), format!("{name}.cmd")] {
                if dir.join(&file).is_file() {
                    return Command::new(dir.join(file));
                }
            }
        }
    }
    Command::new(name)
}

/// Unset for the default account: with the variable, Claude Code looks for its
/// login and state elsewhere, even when it names ~/.claude.
fn use_account(command: &mut Command, account: &Account, is_default: bool) {
    match is_default {
        true => command.env_remove("CLAUDE_CONFIG_DIR"),
        false => command.env("CLAUDE_CONFIG_DIR", &account.dir),
    };
}

/// Runs Claude Code in this terminal instead of this program; returns only on
/// failure.
pub fn code(account: &Account, is_default: bool, args: &[String]) -> anyhow::Error {
    let mut claude = command("claude");
    use_account(claude.args(args), account, is_default);
    #[cfg(unix)]
    let failed = std::os::unix::process::CommandExt::exec(&mut claude);
    #[cfg(not(unix))]
    let failed = match claude.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(e) => e,
    };
    anyhow::Error::new(failed).context(NO_CLAUDE)
}

/// Opens a new terminal window with Claude Code.
pub fn code_in_terminal(account: &Account, is_default: bool, scratch: &Path) -> Result<()> {
    let home = std::env::home_dir().context("no home folder")?;
    if cfg!(windows) {
        let claude = command("claude");
        let mut cmd = Command::new("cmd");
        cmd.args(["/c", "start", "Claude Code", "cmd", "/k"])
            .arg(claude.get_program());
        use_account(&mut cmd, account, is_default);
        cmd.current_dir(home).spawn().context(NO_CLAUDE)?;
        return Ok(());
    }
    // An app has a bare PATH, so `claude` runs through the user's own shell.
    let shell = std::env::var("SHELL").unwrap_or("/bin/sh".into());
    let env = match is_default {
        true => "-u\nCLAUDE_CONFIG_DIR".to_string(),
        false => format!("CLAUDE_CONFIG_DIR={}", account.dir.display()),
    };
    let mut words = vec!["env"];
    words.extend(env.split('\n'));
    words.extend([shell.as_str(), "-lic", "exec claude"]);
    if cfg!(target_os = "macos") {
        // The default app for .command files is the terminal the user prefers.
        std::fs::create_dir_all(scratch)?;
        let file = scratch.join(format!("{}.command", account.name));
        let line: Vec<_> = words.iter().map(|w| quoted(w)).collect();
        let script = format!("#!/bin/sh\ncd\nclear\nexec {}\n", line.join(" "));
        std::fs::write(&file, script)?;
        #[cfg(unix)]
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        return run(Command::new("/usr/bin/open").arg(&file), "a terminal");
    }
    // No standard names the terminal of a Linux desktop; most of these are common.
    let terminals = [
        ("xdg-terminal-exec", ""),
        ("gnome-terminal", "--"),
        ("konsole", "-e"),
        ("kitty", ""),
        ("alacritty", "-e"),
        ("ghostty", "-e"),
        ("xfce4-terminal", "-x"),
        ("x-terminal-emulator", "-e"),
        ("xterm", "-e"),
    ];
    for (terminal, flag) in terminals {
        let mut cmd = Command::new(terminal);
        cmd.args((!flag.is_empty()).then_some(flag))
            .args(&words)
            .current_dir(&home);
        if cmd.stdin(Stdio::null()).spawn().is_ok() {
            return Ok(());
        }
    }
    bail!(
        "no terminal found; run `claude-acct {}` in yours",
        account.name
    )
}

/// One word for a POSIX shell.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

fn run(command: &mut Command, what: &str) -> Result<()> {
    let out = command
        .output()
        .with_context(|| format!("cannot open {what}"))?;
    let error = String::from_utf8_lossy(&out.stderr);
    ensure!(out.status.success(), "cannot open {what}: {}", error.trim());
    Ok(())
}

/// Opens Claude Desktop with the account's profile, or focuses it when it runs.
/// Desktop keeps using the Claude Code settings in ~/.claude.
pub fn desktop(account: &Account) -> Result<()> {
    let profile = account
        .desktop
        .as_ref()
        .map(|d| format!("--user-data-dir={}", d.display()));
    let mut open = if cfg!(target_os = "macos") {
        let ps = Command::new("/bin/ps")
            .args(["-axww", "-o", "pid=,command="])
            .output()?;
        let ps = String::from_utf8_lossy(&ps.stdout);
        if let Some(pid) = running(&ps, account.desktop.as_deref()) {
            return focus(pid);
        }
        // -n lets several accounts run together.
        let mut open = Command::new("/usr/bin/open");
        open.args(["-n", "-a", "Claude"])
            .args(profile.is_some().then_some("--args"));
        open
    } else if cfg!(windows) {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("no LOCALAPPDATA")?);
        // The store-style install starts through an alias; the older one is a plain folder.
        let places = [
            "AnthropicClaude/claude.exe",
            "Microsoft/WindowsApps/Claude.exe",
        ];
        let found = places
            .iter()
            .map(|p| local.join(p))
            .find(|p| p.symlink_metadata().is_ok());
        Command::new(found.context("Claude Desktop is not installed")?)
    } else {
        Command::new("claude-desktop")
    };
    open.args(profile).env_remove("CLAUDE_CONFIG_DIR");
    if cfg!(target_os = "macos") {
        return run(&mut open, "Claude Desktop");
    }
    open.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    open.spawn()
        .context("cannot open Claude Desktop; is it installed?")?;
    Ok(())
}

/// On macOS Desktop does not stop a second copy of a profile, and two would
/// share its files, so the running one comes to the front instead. Delayed,
/// because a clickable shortcut hands the focus back to the last window when it
/// quits.
fn focus(pid: u32) -> Result<()> {
    const SCRIPT: &str = r#"sleep 0.7; exec /usr/bin/osascript -l JavaScript -e 'ObjC.import("AppKit"); function run(a) { $.NSRunningApplication.runningApplicationWithProcessIdentifier(+a[0]).activateWithOptions(3) }' "$0""#;
    let mut sh = Command::new("/bin/sh");
    sh.args(["-c", SCRIPT, &pid.to_string()]);
    sh.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

/// PID of the Desktop that uses this profile (`None`: the original profile).
fn running(ps: &str, profile: Option<&Path>) -> Option<u32> {
    ps.lines().find_map(|line| {
        let (pid, command) = line.trim_start().split_once(' ')?;
        let (before, args) = command.split_once("/Claude.app/Contents/MacOS/Claude")?;
        // Helpers and other tools name the main program only in their arguments.
        if !before.starts_with('/') || before.contains(".app/") {
            return None;
        }
        let used = args.strip_prefix(" --user-data-dir=");
        let ours = match (used, profile) {
            (None, None) => args.is_empty() || args.starts_with(' '),
            (Some(used), Some(dir)) => {
                let rest = used.strip_prefix(&*dir.to_string_lossy());
                rest.is_some_and(|r| r.is_empty() || r.starts_with(" --"))
            }
            _ => false,
        };
        ours.then(|| pid.parse().ok())?
    })
}

/// Makes a shortcut that opens Claude Desktop with this account: an app in
/// ~/Applications (macOS), a Start menu entry (Windows) or a launcher (Linux).
pub fn shortcut(account: &Account, program: &Path) -> Result<String> {
    let home = std::env::home_dir().context("no home folder")?;
    let (first, rest) = account.name.split_at(1);
    let title = format!("Claude {}{rest}", first.to_uppercase());
    let program = program.display().to_string();
    let file = if cfg!(target_os = "macos") {
        home.join("Applications").join(format!("{title}.app"))
    } else if cfg!(windows) {
        let menu = "AppData/Roaming/Microsoft/Windows/Start Menu/Programs";
        home.join(menu).join(format!("{title}.lnk"))
    } else {
        home.join(".local/share/applications")
            .join(format!("claude-acct-{}.desktop", account.name))
    };
    ensure!(!file.exists(), "{} already exists", file.display());
    std::fs::create_dir_all(file.parent().context("no folder")?)?;
    if cfg!(target_os = "macos") {
        let program = program.replace('\\', "\\\\").replace('"', "\\\"");
        let name = &account.name;
        let script = format!("do shell script quoted form of \"{program}\" & \" desktop {name}\"");
        let mut compile = Command::new("/usr/bin/osacompile");
        run(
            compile.arg("-o").arg(&file).args(["-e", &script]),
            "osacompile",
        )?;
    } else if cfg!(windows) {
        // Values go through the environment, so nothing in them is run as code.
        const SCRIPT: &str = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:ACCT_LINK); $s.TargetPath=$env:ACCT_EXE; $s.Arguments=$env:ACCT_ARGS; $s.WindowStyle=7; $s.Save()";
        let mut shell = Command::new("powershell");
        shell
            .args(["-NoProfile", "-Command", SCRIPT])
            .env("ACCT_LINK", &file);
        shell
            .env("ACCT_EXE", &program)
            .env("ACCT_ARGS", format!("desktop {}", account.name));
        run(&mut shell, "powershell")?;
    } else {
        let program = program
            .replace('\\', r"\\\\")
            .replace('"', r#"\\""#)
            .replace('%', "%%");
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={title}\nExec=\"{program}\" desktop {}\nIcon=claude-desktop\nCategories=Utility;\n",
            account.name
        );
        std::fs::write(&file, entry)?;
    }
    Ok(file.display().to_string())
}

/// The command line program, also when the window is running. `None` when the
/// window was installed without it.
pub fn cli() -> Option<PathBuf> {
    let name = format!("claude-acct{}", std::env::consts::EXE_SUFFIX);
    let file = std::env::current_exe().ok()?.with_file_name(name);
    file.is_file().then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_desktop_of_a_profile() {
        let exe = "/Applications/Claude.app/Contents/MacOS/Claude";
        let ps = format!(
            "   9 /Applications/Claude.app/Contents/Frameworks/Claude Helper.app/Contents/MacOS/Claude Helper --user-data-dir=/s/Claude\n\
             \x20 5 grep {exe}\n  11 {exe}\n  22 {exe} --user-data-dir=/s/Claude-Work2\n  33 {exe} --user-data-dir=/s/Claude-Work\n"
        );
        assert_eq!(running(&ps, None), Some(11));
        assert_eq!(running(&ps, Some(Path::new("/s/Claude-Work"))), Some(33));
        assert_eq!(running(&ps, Some(Path::new("/s/Claude-Work2"))), Some(22));
        assert_eq!(running(&ps, Some(Path::new("/s/Claude"))), None);
        assert_eq!(running("", None), None);
    }

    #[test]
    fn shell_words_are_quoted() {
        assert_eq!(quoted("a b$c"), "'a b$c'");
        assert_eq!(quoted("it's"), r"'it'\''s'");
    }
}
