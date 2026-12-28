// Without this, Windows opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The window itself shows problems with the files; this is for no window at all.
    if let Err(e) = clhop::ui::run() {
        eprintln!("clhop-app: {e:#}");
        std::process::exit(1);
    }
}
