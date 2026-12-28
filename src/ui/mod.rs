//! The window: accounts at the left; one account, or all settings, at the right.

mod theme;
mod widgets;

use crate::launch;
use crate::settings::display;
use crate::store::{Info, Row, Store};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::{
    self, Align, Button, CentralPanel, Frame, Id, Key, Layout, Margin, Modal, Modifiers, Panel,
    Popup, RichText, ScrollArea, TextEdit, Ui, ViewportBuilder, vec2,
};
use egui_extras::{Column, TableBuilder};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use theme::palette;
use widgets::*;

const RELOAD: Duration = Duration::from_secs(5);

#[derive(PartialEq, Clone, Copy)]
enum View {
    Account(usize),
    Settings,
}

#[derive(PartialEq, Clone, Copy)]
enum Show {
    All,
    Shared,
    Separate,
    Different,
}

enum Dialog {
    Add {
        name: String,
        dir: String,
        error: String,
    },
    Rename {
        old: String,
        name: String,
        error: String,
    },
    Remove(String),
}

struct App {
    store: Store,
    view: View,
    infos: Vec<Info>,
    rows: Vec<Row>,
    loaded: Instant,
    filter: String,
    show: Show,
    closed: Vec<String>,
    dialog: Option<Dialog>,
    message: Option<Result<String, String>>,
}

/// What a click asks for; done after drawing, when nothing is borrowed.
enum Action {
    Sync,
    Code(usize),
    Desktop(usize),
    Shortcut(usize),
    OwnDesktop(usize),
    Add { name: String, dir: Option<PathBuf> },
    Rename(String, String),
    Remove(String),
    Share(Vec<String>, usize),
    Unshare(Vec<String>),
    UseShared(Vec<String>, usize),
}

pub fn run() -> Result<()> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon-512.png"))?;
    let viewport = ViewportBuilder::default()
        .with_title("Claude Accounts")
        .with_app_id("claude-acct")
        .with_icon(icon)
        .with_inner_size([1080.0, 720.0])
        .with_min_inner_size([760.0, 480.0]);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let opened = match Store::open() {
        Ok(store) => eframe::run_native(
            "claude-acct",
            options,
            Box::new(|cc| {
                theme::install(&cc.egui_ctx);
                Ok(Box::new(App::new(store)))
            }),
        ),
        // Started from an icon, there is no terminal to show this in.
        Err(e) => {
            let text = format!("claude-acct cannot start.\n\n{e:#}");
            eframe::run_ui_native("claude-acct", options, move |ui, _| {
                CentralPanel::default().show(ui, |ui| ui.label(&text));
            })
        }
    };
    opened.map_err(|e| anyhow::anyhow!("cannot open a window: {e}"))
}

impl App {
    fn new(store: Store) -> Self {
        let mut app = App {
            store,
            view: View::Account(0),
            infos: Vec::new(),
            rows: Vec::new(),
            loaded: Instant::now(),
            filter: String::new(),
            show: Show::All,
            closed: Vec::new(),
            dialog: None,
            message: None,
        };
        app.act(Action::Sync);
        app
    }

    fn load(&mut self) -> Result<()> {
        self.loaded = Instant::now();
        self.infos = self
            .store
            .accounts
            .iter()
            .map(|a| self.store.info(a))
            .collect();
        if let View::Account(i) = self.view {
            self.view = View::Account(i.min(self.store.accounts.len() - 1));
        }
        self.rows = self.store.rows()?;
        Ok(())
    }

    fn act(&mut self, action: Action) {
        let result = self.perform(action);
        // Dialogs show their own errors and stay open to correct them.
        if let (Err(e), Some(Dialog::Add { error, .. } | Dialog::Rename { error, .. })) =
            (&result, &mut self.dialog)
        {
            *error = format!("{e:#}");
            return;
        }
        self.dialog = None;
        let result = result.and_then(|message| self.load().map(|()| message));
        self.message = match result {
            Ok(m) if m.is_empty() => None,
            other => Some(other.map_err(|e| format!("{e:#}"))),
        };
    }

    fn perform(&mut self, action: Action) -> Result<String> {
        let store = &mut self.store;
        let name = |store: &Store, i: usize| store.accounts[i].name.clone();
        Ok(match action {
            Action::Sync => {
                store.sync()?;
                String::new()
            }
            Action::Code(i) => {
                store.sync()?;
                let account = &store.accounts[i];
                launch::code_in_terminal(account, store.is_default(account), &store.scratch())?;
                format!("Opening Claude Code as {}", account.name)
            }
            Action::Desktop(i) => {
                store.sync()?;
                launch::desktop(&store.accounts[i])?;
                format!("Opening Claude Desktop as {}", name(store, i))
            }
            Action::Shortcut(i) => {
                let program = launch::cli()
                    .context("the claude-acct command is not installed next to this window")?;
                format!("Made {}", launch::shortcut(&store.accounts[i], &program)?)
            }
            Action::OwnDesktop(i) => {
                let name = name(store, i);
                store.own_original_desktop(&name)?;
                format!("The normal Claude icon belongs to {name} now")
            }
            Action::Add { name, dir } => {
                store.add(&name, dir)?;
                self.view = View::Account(store.accounts.len() - 1);
                store.sync()?;
                format!("Added {name}")
            }
            Action::Rename(old, new) => {
                store.rename(&old, &new)?;
                format!("Renamed {old} to {new}")
            }
            Action::Remove(name) => {
                let dir = store.remove(&name)?;
                self.view = View::Account(0);
                format!("Removed {name}. Its files are still in {}", dir.display())
            }
            Action::Share(path, i) => {
                let from = name(store, i);
                store.share(&path, &from)?;
                format!("{} is shared, with the value of {from}", path.join("."))
            }
            Action::Unshare(path) => {
                store.unshare(&path)?;
                format!(
                    "{} is separate. Every account keeps its value.",
                    path.join(".")
                )
            }
            Action::UseShared(path, i) => {
                let name = name(store, i);
                store.use_shared(&name, &path)?;
                format!("{name} uses the shared {}", path.join("."))
            }
        })
    }

    fn draw(&mut self, ui: &mut Ui) {
        // Usage and settings change while the window is open.
        if self.loaded.elapsed() > RELOAD
            && let Err(e) = self.load()
        {
            self.message = Some(Err(format!("{e:#}")));
        }
        ui.ctx().request_repaint_after(RELOAD);

        let p = palette(ui);
        let mut action = None;
        let side = Frame::new()
            .fill(p.sidebar)
            .inner_margin(Margin::symmetric(10, 14));
        Panel::left("accounts")
            .resizable(false)
            .exact_size(232.0)
            .frame(side)
            .show(ui, |ui| self.sidebar(ui));
        if let Some(message) = self.message.clone() {
            let bar = Frame::new()
                .fill(p.sidebar)
                .inner_margin(Margin::symmetric(24, 8));
            Panel::bottom("message").frame(bar).show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Dismiss").clicked() {
                        self.message = None;
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let text = match message {
                            Ok(m) => RichText::new(m),
                            Err(e) => RichText::new(format!("Error: {e}")).color(p.error),
                        };
                        ui.add(egui::Label::new(text).wrap());
                    });
                });
            });
        }
        let page = Frame::new().fill(p.page).inner_margin(Margin {
            left: 28,
            right: 20,
            top: 22,
            bottom: 0,
        });
        CentralPanel::default()
            .frame(page)
            .show(ui, |ui| match self.view {
                View::Account(i) => {
                    ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| action = self.account(ui, i));
                }
                View::Settings => action = self.settings(ui),
            });
        action = self.show_dialog(ui).or(action);
        if let Some(action) = action {
            self.act(action);
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, (account, info)) in self.store.accounts.iter().zip(&self.infos).enumerate() {
            let usage: Vec<_> = [("5h", &info.five_hour), ("week", &info.week)]
                .into_iter()
                .filter_map(|(label, w)| Some(format!("{label} {:.0}%", w.as_ref()?.percent)))
                .collect();
            let detail = match (&info.login, usage.is_empty()) {
                (None, _) => "Not signed in".into(),
                (_, true) => "Signed in".into(),
                _ => usage.join("   "),
            };
            let selected = self.view == View::Account(i);
            if nav_item(
                ui,
                &account.name,
                Some(&detail),
                Some(p.account(i)),
                selected,
            )
            .clicked()
            {
                self.view = View::Account(i);
            }
        }
        ui.add_space(6.0);
        if ui
            .add(Button::new("Add account…").frame_when_inactive(false))
            .clicked()
        {
            self.dialog = Some(Dialog::Add {
                name: String::new(),
                dir: String::new(),
                error: String::new(),
            });
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        let shared = self.rows.iter().filter(|r| r.shared.is_some()).count();
        let detail = format!("{shared} of {} shared", self.rows.len());
        if nav_item(
            ui,
            "Settings",
            Some(&detail),
            None,
            self.view == View::Settings,
        )
        .clicked()
        {
            self.view = View::Settings;
        }
    }

    fn account(&mut self, ui: &mut Ui, i: usize) -> Option<Action> {
        let p = palette(ui);
        let mut action = None;
        let account = &self.store.accounts[i];
        let info = &self.infos[i];
        ui.horizontal(|ui| {
            dot(ui, p.account(i), 12.0);
            ui.heading(&account.name);
        });
        let login = info
            .login
            .as_deref()
            .unwrap_or("Not signed in. Open Claude Code to sign in.");
        ui.label(RichText::new(login).color(p.quiet));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if primary(ui, "Open Claude Code").clicked() {
                action = Some(Action::Code(i));
            }
            if ui.button("Open Claude Desktop").clicked() {
                action = Some(Action::Desktop(i));
            }
        });

        section(ui, "Usage");
        if info.five_hour.is_none() && info.week.is_none() {
            ui.label(RichText::new("No current usage known. It appears after a reply in Claude Code, once tracking is on.").color(p.quiet));
            ui.horizontal(|ui| {
                ui.label(RichText::new("To turn it on, run").color(p.quiet));
                let command = "claude-acct track-usage";
                ui.monospace(command);
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(command.into());
                }
            });
        }
        for (label, window) in [("5 hours", &info.five_hour), ("Week", &info.week)] {
            if let Some(w) = window {
                meter(
                    ui,
                    label,
                    w.percent,
                    &format!("resets in {}", w.left()),
                    p.account(i),
                );
            }
        }

        let own: Vec<_> = self
            .rows
            .iter()
            .filter(|r| r.overridden(i) || (r.shared.is_none() && r.values[i].is_some()))
            .collect();
        section(ui, "Only in this account");
        if own.is_empty() {
            ui.label(
                RichText::new("Nothing. This account uses the shared settings as they are.")
                    .color(p.quiet),
            );
        }
        let width = ui.available_width() - 16.0;
        for row in own {
            ui.horizontal(|ui| {
                ui.set_width(width);
                cell(ui, width * 0.42, &row.name(), p.text);
                let text = row.values[i]
                    .as_ref()
                    .map_or("not set".into(), |v| display(&row.path, v));
                cell(ui, width * 0.28, &text, p.quiet);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if row.values[i].is_some()
                        && button_for(ui, "Share with all", &row.name()).clicked()
                    {
                        action = Some(Action::Share(row.path.clone(), i));
                    }
                    if row.shared.is_some() && button_for(ui, "Use shared", &row.name()).clicked() {
                        action = Some(Action::UseShared(row.path.clone(), i));
                    }
                });
            });
        }

        section(ui, "Manage");
        ui.label(
            RichText::new(format!(
                "Claude Code folder: {}",
                self.store.tilde(&account.dir)
            ))
            .color(p.quiet),
        );
        let desktop = match &account.desktop {
            Some(dir) => format!("Claude Desktop profile: {}", self.store.tilde(dir)),
            None => "Claude Desktop profile: the one of the normal Claude icon".into(),
        };
        ui.label(RichText::new(desktop).color(p.quiet));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Rename…").clicked() {
                let old = account.name.clone();
                self.dialog = Some(Dialog::Rename { name: old.clone(), old, error: String::new() });
            }
            if ui.button("Make a Desktop shortcut").clicked() {
                action = Some(Action::Shortcut(i));
            }
            if account.desktop.is_some() && ui.button("Use the normal Claude icon")
                .on_hover_text("Opens this account with the normal Claude icon. The account that has it now gets a profile of its own.")
                .clicked()
            {
                action = Some(Action::OwnDesktop(i));
            }
            if i == 0 {
                ui.label(RichText::new("The default account; it always stays.").color(p.quiet));
            } else if ui.button(RichText::new("Remove…").color(p.error)).clicked() {
                self.dialog = Some(Dialog::Remove(account.name.clone()));
            }
        });
        ui.add_space(24.0);
        action
    }

    fn settings(&mut self, ui: &mut Ui) -> Option<Action> {
        let p = palette(ui);
        ui.heading("Settings");
        ui.label(RichText::new("Shared settings are the same in every account, except where an account has its own value.").color(p.quiet));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let field = TextEdit::singleline(&mut self.filter)
                .hint_text("Filter settings")
                .desired_width(if ui.available_width() < 560.0 {
                    130.0
                } else {
                    220.0
                });
            let field = ui.add(field.margin(Margin::symmetric(10, 6)));
            field.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Filter settings")
            });
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                field.request_focus();
            }
            for (show, label) in [
                (Show::All, "All"),
                (Show::Shared, "Shared"),
                (Show::Separate, "Separate"),
                (Show::Different, "Different"),
            ] {
                let label = ui.selectable_label(self.show == show, label);
                if show == Show::Different {
                    label
                        .clone()
                        .on_hover_text("Accounts have different values");
                }
                if label.clicked() {
                    self.show = show;
                }
            }
        });
        ui.add_space(10.0);

        let filter = self.filter.to_lowercase();
        let matches = |r: &&Row| {
            r.name().to_lowercase().contains(&filter)
                && match self.show {
                    Show::All => true,
                    Show::Shared => r.shared.is_some(),
                    Show::Separate => r.shared.is_none(),
                    Show::Different => r.values.iter().any(|v| *v != r.values[0]),
                }
        };
        let rows: Vec<&Row> = self.rows.iter().filter(matches).collect();
        if rows.is_empty() {
            let text = if self.rows.is_empty() {
                "No account has settings yet."
            } else {
                "No setting matches."
            };
            ui.label(RichText::new(text).color(p.quiet));
            return None;
        }
        // A group's line, then its settings, unless it is closed.
        let mut lines = Vec::new();
        let mut group = None;
        for row in &rows {
            let name = (row.path.len() > 1).then_some(row.path[0].as_str());
            if let Some(new) = name
                && name != group
            {
                lines.push(Line::Group(new));
            }
            group = name;
            if !name.is_some_and(|n| self.closed.iter().any(|c| c == n)) {
                lines.push(Line::Setting(row));
            }
        }

        let accounts = &self.store.accounts;
        let mut action = None;
        let mut toggle = None;
        const SWITCH: f32 = 76.0;
        let value_width =
            ((ui.available_width() * 0.6 - SWITCH) / accounts.len() as f32).max(100.0);
        ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
            TableBuilder::new(ui)
                .cell_layout(Layout::left_to_right(Align::Center))
                .auto_shrink(false)
                .column(Column::remainder().at_least(170.0).clip(true))
                .column(Column::exact(SWITCH))
                .columns(Column::exact(value_width).clip(true), accounts.len())
                .header(30.0, |mut header| {
                    header
                        .col(|ui| drop(ui.label(RichText::new("Setting").small().color(p.quiet))));
                    header.col(|ui| drop(ui.label(RichText::new("Shared").small().color(p.quiet))));
                    for (i, account) in accounts.iter().enumerate() {
                        header.col(|ui| {
                            dot(ui, p.account(i), 8.0);
                            ui.label(RichText::new(&account.name).family(theme::strong()));
                        });
                    }
                })
                .body(|body| {
                    body.rows(32.0, lines.len(), |mut table| match &lines[table.index()] {
                        Line::Group(name) => {
                            let inside: Vec<_> =
                                self.rows.iter().filter(|r| r.path[0] == *name).collect();
                            let shared = inside.iter().filter(|r| r.shared.is_some()).count();
                            table.col(|ui| {
                                let open = !self.closed.iter().any(|c| c == name);
                                if disclosure(ui, name, open).clicked() {
                                    toggle = Some(name.to_string());
                                }
                            });
                            table.col(|ui| {
                                let path = vec![name.to_string()];
                                let count =
                                    RichText::new(format!("{shared} of {}", inside.len())).small();
                                let menu = ui.add(Button::new(count).small());
                                menu.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        format!("Share group {name}"),
                                    )
                                });
                                Popup::menu(&menu).show(|ui| {
                                    for (i, a) in accounts.iter().enumerate() {
                                        if ui
                                            .button(format!("Share all, from {}", a.name))
                                            .clicked()
                                        {
                                            action = Some(Action::Share(path.clone(), i));
                                        }
                                    }
                                    if ui
                                        .add_enabled(shared > 0, Button::new("Make all separate"))
                                        .clicked()
                                    {
                                        action = Some(Action::Unshare(path.clone()));
                                    }
                                });
                            });
                            accounts.iter().for_each(|_| drop(table.col(|_| {})));
                        }
                        Line::Setting(row) => {
                            table.col(|ui| {
                                if row.path.len() > 1 {
                                    ui.add_space(22.0);
                                }
                                let name = row.path[row.path.len().min(2) - 1..].join(".");
                                cell(ui, ui.available_width(), &name, p.text);
                            });
                            table.col(|ui| {
                                action = share_switch(ui, row, accounts).or(action.take())
                            });
                            for i in 0..accounts.len() {
                                table.col(|ui| action = value(ui, row, i).or(action.take()));
                            }
                        }
                    });
                });
        });
        if let Some(name) = toggle {
            match self.closed.iter().position(|c| *c == name) {
                Some(i) => drop(self.closed.remove(i)),
                None => self.closed.push(name),
            }
        }
        action
    }

    fn show_dialog(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut dialog = self.dialog.take()?;
        let mut action = None;
        let mut close = false;
        let modal = Modal::new(Id::new("dialog")).frame(Frame::popup(ui.style()).inner_margin(20)).show(ui.ctx(), |ui| {
            ui.set_width(380.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            let title = match &dialog {
                Dialog::Add { .. } => "Add account".into(),
                Dialog::Rename { old, .. } => format!("Rename {old}"),
                Dialog::Remove(name) => format!("Remove {name}?"),
            };
            ui.label(RichText::new(title).size(17.0).family(theme::strong()));
            let mut enter = false;
            let ok = match &mut dialog {
                Dialog::Add { name, dir, error } => {
                    enter |= field(ui, "Name", name, "work", true);
                    enter |= field(ui, "Existing Claude Code folder (optional)", dir, "Leave empty to make a new one", false);
                    problem(ui, error);
                    let add = || Action::Add {
                        name: name.trim().into(),
                        dir: Some(dir.trim()).filter(|d| !d.is_empty()).map(PathBuf::from),
                    };
                    ("Add account", !name.trim().is_empty(), add())
                }
                Dialog::Rename { old, name, error } => {
                    enter |= field(ui, "New name", name, "", true);
                    problem(ui, error);
                    let new = name.trim();
                    ("Rename", !new.is_empty() && new != old, Action::Rename(old.clone(), new.into()))
                }
                Dialog::Remove(name) => {
                    ui.label("It disappears from this list. Its login, history and settings stay on disk, and you can add its folder again.");
                    ("Remove", true, Action::Remove(name.clone()))
                }
            };
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (label, enabled, run) = ok;
                let clicked = ui.add_enabled_ui(enabled, |ui| primary(ui, label).clicked()).inner;
                if clicked || (enter && enabled) {
                    action = Some(run);
                }
                close = ui.button("Cancel").clicked();
            });
        });
        if !close && !modal.should_close() {
            self.dialog = Some(dialog);
        }
        // `~` is a habit from the shell, which is not involved here.
        if let Some(Action::Add { dir: Some(dir), .. }) = &mut action
            && let (Ok(rest), Some(home)) = (dir.strip_prefix("~"), std::env::home_dir())
        {
            *dir = home.join(rest);
        }
        if let (Some(Action::Add { dir: Some(dir), .. }), Some(Dialog::Add { error, .. })) =
            (&action, &mut self.dialog)
            && let Err(e) = (|| {
                ensure!(dir.is_dir(), "{} is not a folder", dir.display());
                Ok(())
            })()
        {
            *error = e.to_string();
            return None;
        }
        action
    }
}

enum Line<'a> {
    Group(&'a str),
    Setting(&'a Row),
}

/// Turns sharing on or off. When accounts disagree, asks whose value to share.
fn share_switch(ui: &mut Ui, row: &Row, accounts: &[crate::store::Account]) -> Option<Action> {
    let on = row.shared.is_some();
    let response = switch(ui, on, &format!("Share {}", row.name()));
    let set: Vec<_> = (0..row.values.len())
        .filter(|&i| row.values[i].is_some())
        .collect();
    let agree = set.iter().all(|&i| row.values[i] == row.values[set[0]]);
    if on || agree {
        return response.clicked().then(|| match on {
            true => Action::Unshare(row.path.clone()),
            false => Action::Share(row.path.clone(), set[0]),
        });
    }
    let mut action = None;
    Popup::menu(&response).show(|ui| {
        ui.label(
            RichText::new("Which value to share?")
                .small()
                .color(palette(ui).quiet),
        );
        for i in set {
            let text = display(&row.path, row.values[i].as_ref().unwrap());
            if ui
                .button(format!("{}: {}", accounts[i].name, short(&text, 36)))
                .clicked()
            {
                action = Some(Action::Share(row.path.clone(), i));
            }
        }
    });
    action
}

/// One account's value. Its own value of a shared setting has the account's
/// color and a menu.
fn value(ui: &mut Ui, row: &Row, i: usize) -> Option<Action> {
    let p = palette(ui);
    let text = row.values[i]
        .as_ref()
        .map_or("not set".into(), |v| display(&row.path, v));
    if !row.overridden(i) {
        let quiet = row.shared.is_some() || row.values[i].is_none();
        cell(
            ui,
            ui.available_width(),
            &text,
            if quiet { p.quiet } else { p.text },
        );
        return None;
    }
    let mut action = None;
    let label = RichText::new(format!("Own: {}", short(&text, 14))).color(p.account(i));
    let button = ui.add(Button::new(label).small()).on_hover_text(&text);
    Popup::menu(&button).show(|ui| {
        let shared = display(&row.path, row.shared.as_ref().unwrap());
        if ui
            .button(format!("Use the shared value: {}", short(&shared, 36)))
            .clicked()
        {
            action = Some(Action::UseShared(row.path.clone(), i));
        }
        if row.values[i].is_some() && ui.button("Share this value instead").clicked() {
            action = Some(Action::Share(row.path.clone(), i));
        }
    });
    action
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(26.0);
    ui.label(RichText::new(title).size(15.0).family(theme::strong()));
    ui.add_space(2.0);
}

/// A labeled text field. True when Enter was pressed in it.
fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str, focus: bool) -> bool {
    let label = ui.label(label);
    let edit = TextEdit::singleline(text)
        .hint_text(hint)
        .desired_width(f32::INFINITY);
    let edit = ui
        .add(edit.margin(Margin::symmetric(10, 6)))
        .labelled_by(label.id);
    // Only when the dialog opens, or Tab could never leave the field.
    let seen = Id::new(("focused", label.id));
    if focus
        && ui.ctx().memory(|m| m.focused().is_none())
        && !ui.data(|d| d.get_temp(seen).unwrap_or(false))
    {
        edit.request_focus();
        ui.data_mut(|d| d.insert_temp(seen, true));
    }
    edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn problem(ui: &mut Ui, error: &str) {
    if !error.is_empty() {
        ui.label(RichText::new(error).color(palette(ui).error));
    }
}

fn primary(ui: &mut Ui, label: &str) -> egui::Response {
    let p = palette(ui);
    let text = RichText::new(label).color(p.page).family(theme::strong());
    ui.add(Button::new(text).fill(p.text).min_size(vec2(0.0, 30.0)))
}

#[cfg(test)]
mod tests;
