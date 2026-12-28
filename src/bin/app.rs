// Without this, Windows opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The window itself shows problems with the files; this is for no window at all.
    if let Err(e) = claude_acct::ui::run() {
        eprintln!("claude-acct-app: {e:#}");
        std::process::exit(1);
    }
}
