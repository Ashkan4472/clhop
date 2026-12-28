//! The terminal interface.

use crate::launch;
use crate::settings::display;
use crate::store::{Info, Row, Store};
use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Paragraph, Row as TableRow, Table, TableState};
use ratatui::{DefaultTerminal, Frame};

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Accounts,
    Settings,
}

enum Mode {
    Normal,
    Add(String),
    Remove(String),
    Filter,
}

struct App<'a> {
    store: &'a mut Store,
    tab: Tab,
    mode: Mode,
    infos: Vec<Info>,
    rows: Vec<Row>,
    filter: String,
    accounts: TableState,
    settings: TableState,
    /// Selected account column on the settings tab.
    column: usize,
    message: String,
}

enum Next {
    Stay,
    Quit,
    Start(String),
}

/// Returns the account to start Claude Code with, if one was chosen.
pub fn run(store: &mut Store) -> Result<Option<String>> {
    let mut app = App::new(store)?;
    ratatui::run(|terminal: &mut DefaultTerminal| {
        loop {
            terminal.draw(|frame| app.draw(frame))?;
            if let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                match app.key(key) {
                    Next::Stay => {}
                    Next::Quit => return Ok(None),
                    Next::Start(name) => return Ok(Some(name)),
                }
            }
        }
    })
}

impl<'a> App<'a> {
    fn new(store: &'a mut Store) -> Result<Self> {
        let mut app = App {
            store,
            tab: Tab::Accounts,
            mode: Mode::Normal,
            infos: Vec::new(),
            rows: Vec::new(),
            filter: String::new(),
            accounts: TableState::default().with_selected(0),
            settings: TableState::default().with_selected(0),
            column: 0,
            message: String::new(),
        };
        app.load()?;
        Ok(app)
    }

    fn load(&mut self) -> Result<()> {
        self.infos = self
            .store
            .accounts
            .iter()
            .map(|a| self.store.info(a))
            .collect();
        self.rows = self.store.rows()?;
        self.column = self.column.min(self.store.accounts.len() - 1);
        Ok(())
    }

    fn visible(&self) -> Vec<&Row> {
        let filter = self.filter.to_lowercase();
        self.rows
            .iter()
            .filter(|r| r.name().to_lowercase().contains(&filter))
            .collect()
    }

    /// Reloads and shows what happened.
    fn done(&mut self, result: Result<String>) {
        let result = result.and_then(|m| self.load().map(|()| m));
        self.message = result.unwrap_or_else(|e| format!("Error: {e:#}"));
    }

    fn key(&mut self, key: KeyEvent) -> Next {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Next::Quit;
        }
        self.message.clear();
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Add(mut name) => match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    let result = self.store.add(&name, None).and_then(|()| self.store.sync());
                    self.done(result.map(|_| {
                        format!("Added {name}. Press Enter on it to start Claude Code and sign in.")
                    }));
                }
                code => {
                    edit(&mut name, code);
                    self.mode = Mode::Add(name);
                }
            },
            Mode::Remove(name) => {
                if key.code == KeyCode::Char('y') {
                    let result = self.store.remove(&name);
                    self.done(result.map(|d| {
                        format!("Removed {name}. Its files are still in {}", d.display())
                    }));
                }
            }
            Mode::Filter => match key.code {
                KeyCode::Enter => {}
                KeyCode::Esc => self.filter.clear(),
                code => {
                    edit(&mut self.filter, code);
                    self.settings.select(Some(0));
                    self.mode = Mode::Filter;
                }
            },
            Mode::Normal => return self.normal(key.code),
        }
        Next::Stay
    }

    fn normal(&mut self, code: KeyCode) -> Next {
        let table = match self.tab {
            Tab::Accounts => &mut self.accounts,
            Tab::Settings => &mut self.settings,
        };
        match code {
            KeyCode::Char('q') => return Next::Quit,
            KeyCode::Tab | KeyCode::BackTab => {
                self.tab = if self.tab == Tab::Accounts {
                    Tab::Settings
                } else {
                    Tab::Accounts
                }
            }
            KeyCode::Down | KeyCode::Char('j') => table.select_next(),
            KeyCode::Up | KeyCode::Char('k') => table.select_previous(),
            KeyCode::PageDown => table.scroll_down_by(10),
            KeyCode::PageUp => table.scroll_up_by(10),
            KeyCode::Home | KeyCode::Char('g') => table.select_first(),
            KeyCode::End | KeyCode::Char('G') => table.select_last(),
            _ if self.tab == Tab::Accounts => return self.account_key(code),
            _ => self.setting_key(code),
        }
        Next::Stay
    }

    fn account_key(&mut self, code: KeyCode) -> Next {
        let i = self
            .accounts
            .selected()
            .unwrap_or(0)
            .min(self.store.accounts.len() - 1);
        let name = self.store.accounts[i].name.clone();
        match code {
            KeyCode::Enter => return Next::Start(name),
            KeyCode::Char('d') => {
                let result = self
                    .store
                    .sync()
                    .and_then(|_| launch::desktop(&self.store.accounts[i]));
                self.done(result.map(|()| format!("Opening Claude Desktop with {name}")));
            }
            KeyCode::Char('a') => self.mode = Mode::Add(String::new()),
            KeyCode::Char('x') if i == 0 => {
                self.message = format!("{name} is the default account (~/.claude) and always stays")
            }
            KeyCode::Char('x') => self.mode = Mode::Remove(name),
            _ => {}
        }
        Next::Stay
    }

    fn setting_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Left | KeyCode::Char('h') => self.column = self.column.saturating_sub(1),
            KeyCode::Right | KeyCode::Char('l') => {
                self.column = (self.column + 1).min(self.store.accounts.len() - 1)
            }
            KeyCode::Char('/') => self.mode = Mode::Filter,
            KeyCode::Char(c @ ('s' | 'S' | 'u' | 'U' | 'r')) => {
                let i = self.settings.selected().unwrap_or(0);
                let rows = self.visible();
                let Some(row) = rows.get(i.min(rows.len().saturating_sub(1))) else {
                    return;
                };
                // Capitals act on the whole group.
                let depth = if c.is_uppercase() { 1 } else { row.path.len() };
                let path = row.path[..depth].to_vec();
                let name = path.join(".");
                let account = self.store.accounts[self.column].name.clone();
                let result = match c {
                    's' | 'S' => self.store.share(&path, &account)
                        .map(|_| format!("{name} is shared, with the value of {account}. Accounts with their own value keep it.")),
                    'u' | 'U' => self.store.unshare(&path)
                        .map(|()| format!("{name} is separate now. Every account keeps its value.")),
                    _ => self.store.use_shared(&account, &path)
                        .map(|()| format!("{account} uses the shared {name}")),
                };
                self.done(result);
            }
            _ => {}
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        let detail = if self.tab == Tab::Settings {
            self.store.accounts.len() as u16 + 3
        } else {
            0
        };
        let [head, body, info, message, help] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(4),
            Constraint::Length(detail),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());

        let tab = |t: Tab, label: &'static str| {
            if self.tab == t {
                label.reversed().bold()
            } else {
                label.dim()
            }
        };
        frame.render_widget(
            Line::from(vec![
                " claude-acct  ".bold(),
                tab(Tab::Accounts, " Accounts "),
                " ".into(),
                tab(Tab::Settings, " Settings "),
            ]),
            head,
        );
        let help_text = match (&self.mode, self.tab) {
            (Mode::Add(_), _) => "Enter add · Esc cancel",
            (Mode::Remove(_), _) => "y remove · any other key cancel",
            (Mode::Filter, _) => "Enter keep · Esc clear",
            (_, Tab::Accounts) => {
                "Enter Claude Code · d Desktop · a add · x remove · Tab settings · q quit"
            }
            (_, Tab::Settings) => {
                "←→ account · s share its value · u separate · S/U whole group · r use shared · / filter · Tab accounts · q quit"
            }
        };
        frame.render_widget(Line::from(format!(" {help_text}")).dim(), help);
        let prompt = match &self.mode {
            Mode::Add(name) => Line::from(format!(" Name of the new account: {name}█")),
            Mode::Remove(name) => {
                Line::from(format!(" Remove {name} from the list? Its files are kept.")).yellow()
            }
            Mode::Filter => Line::from(format!(" Filter: {}█", self.filter)),
            Mode::Normal if self.message.is_empty() && !self.filter.is_empty() => {
                Line::from(format!(" Filter: {}", self.filter)).dim()
            }
            Mode::Normal if self.message.starts_with("Error") => {
                Line::from(format!(" {}", self.message)).red()
            }
            Mode::Normal => Line::from(format!(" {}", self.message)).green(),
        };
        frame.render_widget(prompt, message);

        let selected = Style::new().add_modifier(Modifier::REVERSED);
        if self.tab == Tab::Accounts {
            let rows =
                self.store
                    .accounts
                    .iter()
                    .zip(&self.infos)
                    .enumerate()
                    .map(|(i, (a, info))| {
                        let text =
                            |w: &Option<_>| w.as_ref().map_or("–".into(), ToString::to_string);
                        TableRow::new([
                            Cell::from(if i == 0 {
                                format!("{} (default)", a.name)
                            } else {
                                a.name.clone()
                            }),
                            Cell::from(info.login.clone().unwrap_or("not signed in".into())),
                            Cell::from(text(&info.five_hour)),
                            Cell::from(text(&info.week)),
                        ])
                    });
            let widths = [
                Constraint::Fill(2),
                Constraint::Fill(4),
                Constraint::Fill(3),
                Constraint::Fill(3),
            ];
            let table = Table::new(rows, widths)
                .header(TableRow::new(["Account", "Login", "5-hour usage", "Weekly usage"]).bold())
                .row_highlight_style(selected)
                .block(Block::bordered());
            frame.render_stateful_widget(table, body, &mut self.accounts);
            return;
        }

        let rows = self.visible();
        let lines: Vec<_> = rows
            .iter()
            .map(|row| {
                let mut cells = vec![
                    Cell::from(row.name()),
                    if row.shared.is_some() {
                        Cell::from("shared").green()
                    } else {
                        Cell::from("separate").dim()
                    },
                ];
                cells.extend(row.values.iter().enumerate().map(|(i, v)| {
                    let text = v
                        .as_ref()
                        .map_or("not set".into(), |v| display(&row.path, v));
                    let cell = Cell::from(text);
                    match (row.overridden(i), v) {
                        (true, _) => cell.yellow(),
                        (_, None) => cell.dim(),
                        _ => cell,
                    }
                }));
                TableRow::new(cells)
            })
            .collect();
        let mut header = vec![Cell::from("Setting"), Cell::from("")];
        header.extend(self.store.accounts.iter().enumerate().map(|(i, a)| {
            if i == self.column {
                Cell::from(format!("▸ {}", a.name)).fg(Color::Cyan)
            } else {
                Cell::from(format!("  {}", a.name))
            }
        }));
        let mut widths = vec![Constraint::Fill(3), Constraint::Length(8)];
        widths.extend(self.store.accounts.iter().map(|_| Constraint::Fill(2)));
        let mut details = Vec::new();
        let mut title = String::new();
        if let Some(row) = self
            .settings
            .selected()
            .and_then(|i| rows.get(i.min(rows.len().saturating_sub(1))))
        {
            title = format!(" {} ", row.name());
            let text = |v: &Option<_>| {
                v.as_ref()
                    .map_or("not set".into(), |v| display(&row.path, v))
            };
            let shared = if row.shared.is_some() {
                text(&row.shared)
            } else {
                "no".into()
            };
            details.push(Line::from(vec![
                Span::from("shared: ").bold(),
                shared.into(),
            ]));
            for (i, a) in self.store.accounts.iter().enumerate() {
                let note = if row.overridden(i) {
                    "  (own value; r = use shared)"
                } else {
                    ""
                };
                details.push(Line::from(vec![
                    format!("{}: ", a.name).bold(),
                    text(&row.values[i]).into(),
                    note.yellow(),
                ]));
            }
        }
        let table = Table::new(lines, widths)
            .header(TableRow::new(header).bold())
            .row_highlight_style(selected)
            .block(Block::bordered());
        frame.render_stateful_widget(table, body, &mut self.settings);
        frame.render_widget(
            Paragraph::new(details).block(Block::bordered().title(title)),
            info,
        );
    }
}

fn edit(text: &mut String, code: KeyCode) {
    match code {
        KeyCode::Char(c) => text.push(c),
        KeyCode::Backspace => {
            text.pop();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn screen(app: &mut App) -> String {
        let mut terminal = Terminal::new(TestBackend::new(110, 20)).unwrap();
        terminal.draw(|f| app.draw(f)).unwrap();
        terminal.backend().to_string()
    }

    fn press(app: &mut App, keys: &str) {
        for c in keys.chars() {
            let code = match c {
                '\n' => KeyCode::Enter,
                '\t' => KeyCode::Tab,
                '>' => KeyCode::Right,
                c => KeyCode::Char(c),
            };
            app.key(code.into());
        }
    }

    #[test]
    fn add_share_and_remove_with_keys() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join(".claude")).unwrap();
        let settings = r#"{"env": {"T": "s3cret"}, "model": "opus"}"#;
        std::fs::write(tmp.path().join(".claude/settings.json"), settings).unwrap();
        let mut store = Store::at(tmp.path().into()).unwrap();
        let mut app = App::new(&mut store).unwrap();

        press(&mut app, "awork\n");
        assert!(screen(&mut app).contains("Added work"));
        press(&mut app, "\t/model\ns");
        let s = screen(&mut app);
        assert!(
            s.contains("model is shared") && s.contains("work: opus"),
            "{s}"
        );
        press(&mut app, "/");
        app.key(KeyCode::Esc.into());
        assert!(!screen(&mut app).contains("s3cret"));
        press(&mut app, "\tjx");
        assert!(screen(&mut app).contains("Remove work"));
        press(&mut app, "y");
        assert_eq!(app.store.accounts.len(), 1);
        press(&mut app, "x"); // the default account stays, also with a stale selection
        assert_eq!(app.store.accounts.len(), 1);
    }
}
