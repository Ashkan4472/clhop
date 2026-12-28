use super::*;
use eframe::egui::accesskit::Role;
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::json;
use std::fs;

/// Two accounts with invented settings, in a temporary home folder.
fn demo() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let hour = 3600;
    for (dir, state, email, plan, used, settings) in [
        (
            ".claude",
            ".claude.json",
            "sam@example.com",
            "claude_pro",
            [64, 31],
            json!({
                "model": "opus", "theme": "light", "editorMode": "vim", "effortLevel": "high",
                "env": {"HTTPS_PROXY": "http://secret.example"},
                "enabledPlugins": {"formatter@tools": true, "code-review@tools": true, "music@fun": true},
                "permissions": {"defaultMode": "auto", "allow": ["Bash(git status)", "Bash(ls)"]}
            }),
        ),
        (
            ".claude-work",
            ".claude-work/.claude.json",
            "sam@company.example",
            "claude_team",
            [12, 48],
            json!({
                "theme": "dark", "editorMode": "vim", "effortLevel": "high",
                "enabledPlugins": {"formatter@tools": true, "code-review@tools": true, "tickets@company": true}
            }),
        ),
    ] {
        fs::create_dir(home.join(dir)).unwrap();
        fs::write(home.join(dir).join("settings.json"), settings.to_string()).unwrap();
        let login = json!({"oauthAccount": {"emailAddress": email, "organizationType": plan}});
        fs::write(home.join(state), login.to_string()).unwrap();
        let store = Store::at(home.into()).unwrap();
        let now = crate::store::now();
        let usage = json!({
            "five_hour": {"used_percentage": used[0], "resets_at": now + 2 * hour + 900},
            "seven_day": {"used_percentage": used[1], "resets_at": now + 75 * hour},
        });
        let file = store.usage_file(&home.join(dir));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, usage.to_string()).unwrap();
    }
    let mut store = Store::at(home.into()).unwrap();
    store.rename("default", "personal").unwrap();
    store.add("work", None).unwrap();
    for key in ["editorMode", "effortLevel", "theme"] {
        store.share(&[key.into()], "personal").unwrap();
    }
    for key in ["formatter@tools", "code-review@tools"] {
        store
            .share(&["enabledPlugins".into(), key.into()], "personal")
            .unwrap();
    }
    (tmp, store)
}

fn open(store: Store, theme: egui::Theme) -> Harness<'static, App> {
    open_at(store, theme, 1.0)
}

fn open_at(store: Store, theme: egui::Theme, scale: f32) -> Harness<'static, App> {
    let mut ready = false;
    let draw = move |ui: &mut Ui, app: &mut App| {
        if !std::mem::replace(&mut ready, true) {
            theme::install(ui.ctx());
            return; // fonts arrive with the next pass
        }
        app.draw(ui);
    };
    let builder = Harness::builder()
        .with_size([1080.0, 720.0])
        .with_theme(theme);
    let builder = builder.with_pixels_per_point(scale).with_max_steps(60);
    let mut window = builder.build_ui_state(draw, App::new(store));
    window.run_ok();
    window
}

fn click(window: &mut Harness<App>, label: &str) {
    // A dialog's title can say the same as its button.
    let button = window.query_by_role_and_label(Role::Button, label);
    button.unwrap_or_else(|| window.get_by_label(label)).click();
    window.run_ok();
}

fn row<'a>(window: &'a Harness<App>, name: &str) -> &'a Row {
    window
        .state()
        .rows
        .iter()
        .find(|r| r.name() == name)
        .unwrap()
}

#[test]
fn share_and_unshare_with_the_switch() {
    let (_tmp, store) = demo();
    let mut window = open(store, egui::Theme::Dark);
    window.set_size(vec2(1080.0, 1000.0)); // every row in view
    click(&mut window, "Settings");
    click(&mut window, "Share editorMode");
    assert!(row(&window, "editorMode").shared.is_none());
    assert_eq!(
        row(&window, "editorMode").values,
        vec![Some(json!("vim")); 2]
    );
    // One account has a value: shared at once, and the other gets it.
    click(&mut window, "Share model");
    assert_eq!(row(&window, "model").values, vec![Some(json!("opus")); 2]);
    // Different values: the switch asks first.
    click(&mut window, "Share theme");
    click(&mut window, "Share theme");
    assert!(row(&window, "theme").shared.is_none());
    click(&mut window, "work: dark");
    assert_eq!(row(&window, "theme").shared, Some(json!("dark")));
    // The account that disagrees keeps its value until told otherwise.
    click(&mut window, "Own: light");
    click(&mut window, "Use the shared value: dark");
    assert_eq!(row(&window, "theme").values, vec![Some(json!("dark")); 2]);
}

#[test]
fn share_a_group_and_close_it() {
    let (_tmp, store) = demo();
    let mut window = open(store, egui::Theme::Light);
    click(&mut window, "Settings");
    click(&mut window, "Share group enabledPlugins");
    click(&mut window, "Share all, from work");
    assert!(
        row(&window, "enabledPlugins.tickets@company")
            .shared
            .is_some()
    );
    assert!(row(&window, "enabledPlugins.music@fun").shared.is_none());
    click(&mut window, "enabledPlugins");
    assert!(
        window
            .query_by_label("Share enabledPlugins.music@fun")
            .is_none()
    );
}

#[test]
fn add_rename_and_remove_an_account() {
    let (tmp, store) = demo();
    let mut window = open(store, egui::Theme::Light);
    let names = |w: &Harness<App>| {
        w.state()
            .store
            .accounts
            .iter()
            .map(|a| a.name.clone())
            .collect::<Vec<_>>()
    };
    let enter = |w: &mut Harness<App>, field: &str, text: &str| {
        w.get_by_label(field).click();
        w.run_ok();
        w.key_press_modifiers(Modifiers::COMMAND, Key::A);
        w.run_ok();
        w.get_by_label(field).type_text(text);
        w.run_ok();
    };
    click(&mut window, "Add account…");
    enter(&mut window, "Name", "work");
    click(&mut window, "Add account");
    window.get_by_label_contains("already an account"); // the dialog stays, with the reason
    enter(&mut window, "Name", "client");
    window.key_press(Key::Enter);
    window.run_ok();
    assert_eq!(names(&window), ["personal", "work", "client"]);
    assert!(window.state().view == View::Account(2));
    click(&mut window, "Rename…");
    enter(&mut window, "New name", "agency");
    click(&mut window, "Rename");
    assert_eq!(names(&window), ["personal", "work", "agency"]);
    click(&mut window, "Remove…");
    click(&mut window, "Cancel");
    assert_eq!(names(&window).len(), 3);
    click(&mut window, "Remove…");
    click(&mut window, "Remove");
    assert_eq!(names(&window), ["personal", "work"]);
    assert!(tmp.path().join(".claude-client/settings.json").exists());
    assert!(
        window.query_by_label("Remove…").is_none(),
        "the default account stays"
    );
}

#[test]
fn secrets_stay_hidden() {
    let (_tmp, store) = demo();
    let mut window = open(store, egui::Theme::Dark);
    assert!(window.query_by_label_contains("secret.example").is_none());
    click(&mut window, "Settings");
    window.get_by_label("Share env.HTTPS_PROXY");
    assert!(window.query_by_label_contains("secret.example").is_none());
}

/// Renders the pictures of the README: `cargo test pictures -- --ignored`.
#[test]
#[ignore = "needs a GPU, and writes to docs/"]
fn pictures() {
    // At this scale the harness clicks in the wrong place.
    let press = |w: &mut Harness<App>, label: &str| {
        w.get_by_label(label).click_accesskit();
        w.run_ok();
    };
    let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    fs::create_dir_all(&docs).unwrap();
    for (theme, name) in [(egui::Theme::Light, "light"), (egui::Theme::Dark, "dark")] {
        let (_tmp, store) = demo();
        let mut window = open_at(store, theme, 2.0);
        let save = |w: &mut Harness<App>, view: &str| {
            w.run_ok();
            let mut picture = w.render().unwrap();
            // The harness puts a margin around the window.
            let (width, height) = (picture.width() - 32, picture.height() - 32);
            let picture = image::imageops::crop(&mut picture, 16, 16, width, height).to_image();
            picture
                .save(docs.join(format!("{view}-{name}.png")))
                .unwrap();
        };
        save(&mut window, "account");
        press(&mut window, "Settings");
        save(&mut window, "settings");
        if name == "dark" {
            press(&mut window, "Own: dark");
            save(&mut window, "check-menu");
            window.key_press(Key::Escape);
            window.run_ok();
            press(&mut window, "Add account…");
            save(&mut window, "check-dialog");
            window.key_press(Key::Escape);
            window.run_ok();
            window.set_size(vec2(760.0, 480.0));
            save(&mut window, "check-small");
        }
    }
}
