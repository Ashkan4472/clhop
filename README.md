# clhop

Hop between Claude accounts: run several Claude accounts side by side, for example a personal and a work one, and choose which settings they share. For Claude Code and Claude Desktop, on macOS, Windows and Linux.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/settings-dark.png">
  <img src="docs/settings-light.png" alt="The settings table: a switch per setting shares it between the personal and the work account">
</picture>

- **Side by side.** Every account has its own login, history and usage limits. Nothing is signed out when you change, and both can run at once.
- **Shared or separate, per setting.** One switch keeps a setting the same everywhere. An account can still have a value of its own.
- **Usage at a glance.** The 5-hour and weekly usage of every account, without calling an API.
- **Three ways to use it.** An app, a terminal interface and a command line.

Not affiliated with Anthropic.

## Install

Download from the [latest release](https://github.com/Ashkan4472/clhop/releases/latest):

| System | File |
| --- | --- |
| macOS (Apple silicon) | `…_aarch64.dmg` |
| macOS (Intel) | `…_x64.dmg` |
| Windows | `…-setup.exe` |
| Ubuntu, Debian | `….deb` |
| Other Linux | `….AppImage` |

The app is not signed with a paid certificate, so the system asks before the first start:

- **macOS:** open it once, then choose *Open Anyway* in System Settings → Privacy & Security.
- **Windows:** choose *More info*, then *Run anyway*.

The `clhop` command comes with it. The `.deb` puts it on your path. Elsewhere, link to it or add its folder to your path:

- **macOS:** `sudo ln -s "/Applications/clhop.app/Contents/MacOS/clhop" /usr/local/bin/`
- **Windows:** the install folder, usually `%LOCALAPPDATA%\clhop`

The AppImage holds the app only. With [Rust](https://rustup.rs) 1.92 or newer, this builds the command and the app from source:

```
cargo install --git https://github.com/Ashkan4472/clhop
```

Add `--no-default-features` for the command alone.

### What is tested

Claude Code accounts and the shared settings are tested on all three systems. Opening several Claude Desktops was tried on macOS only. On Windows and Linux it uses the same technique, but nobody has confirmed it yet; please open an issue with what you find.

## Use

`~/.claude`, the folder plain `claude` uses, is always the first, default account.

```
clhop                        show accounts, logins and usage
clhop add work               add an account (new folder ~/.claude-work)
clhop add work --dir PATH    add an existing config folder
clhop work [args...]         start Claude Code; the arguments go to claude
clhop tui                    manage everything in the terminal
clhop ui                     open the app
```

A new account signs in the first time you start it. `rename` changes a name; `remove` forgets an account and keeps its files.

### Claude Desktop

```
clhop desktop work                  open Desktop with this account
clhop shortcut work                 make a "Claude Work" shortcut
clhop desktop work --own-original   open this account with the normal Claude icon
```

The normal Claude icon opens the default account unless you change that. Other accounts get a Desktop profile of their own, where you sign in once. Close the other Desktop windows while you sign in: the browser may return to the wrong one. Claude Code inside Desktop uses the settings in `~/.claude`, whichever account is open.

### Shared settings

Nothing is shared until you choose it:

```
clhop settings                             list settings and who has what
clhop share enabledPlugins --from default  share a setting or a whole group
clhop unshare model                        stop; every account keeps its value
clhop use-shared theme work                drop an account's own value
```

- An account's own value wins. Sharing fills in accounts that have no value; it never overwrites a different one.
- Changing a shared setting inside one account, for example with `/config`, makes that value the account's own. Share it to change it for all.
- Lists, such as `permissions.allow` or the hooks of one event, are one value.
- Skill folders in `~/.clhop/skills/` are linked into every account.

Changes apply when you make them and at every start through `clhop`. After editing `~/.clhop/settings.json` by hand, run `clhop sync`. MCP servers and `CLAUDE.md` are not shared yet.

The shared settings can contain secrets, such as tokens under `env`. On macOS and Linux only you can read the file, and values under `env` are hidden in the app and the terminal. Do not publish `~/.clhop`.

### Usage

Claude Code tells its status line how much of the limits is used. `clhop track-usage` adds a status line that remembers it. If you have a status line already, wrap it instead:

```json
"statusLine": { "type": "command", "command": "clhop statusline -- your-command" }
```

The numbers are those of the account's last reply in Claude Code. Use on claude.ai or another computer shows after the next one.

## Develop

| Path | Holds |
| --- | --- |
| `src/settings.rs` | The sharing rules, as pure functions |
| `src/store.rs` | Accounts and shared settings on disk |
| `src/launch.rs` | Starting Claude Code and Desktop, per system |
| `src/statusline.rs` | Usage tracking |
| `src/main.rs`, `src/tui.rs`, `src/ui/` | The three interfaces |

`cargo test` works in temporary folders and never touches your accounts. `cargo test --lib pictures -- --ignored` renders the pictures above.

A tag like `v0.1.0` builds the Windows and Linux installers with [cargo-packager](https://github.com/crabnebula-dev/cargo-packager) into a draft release. The macOS ones are built on a Mac, as GitHub's machines for it are often not available. `./release-macos.sh v0.1.0` builds them, adds them to the draft and publishes it.

MIT license. The app includes [IBM Plex Sans](https://github.com/IBM/plex), under the SIL Open Font License.
