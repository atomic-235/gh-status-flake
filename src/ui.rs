use crate::model::{filter, sort, state_label, summarize, RepoRun, SortKey, State};
use anyhow::Result;
use chrono::Local;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row as TuiRow, Table, TableState, Wrap};
use ratatui::Terminal;
use std::io::Stdout;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct App {
    pub repos: Vec<RepoRun>,
    pub filter: String,
    pub input_mode: bool,
    pub sort: SortKey,
    pub desc: bool,
    pub selected: usize,
    pub detail: bool,
    pub last_error: Option<String>,
    pub refreshed_at: Option<String>,
}

impl App {
    pub fn new(repos: Vec<RepoRun>) -> Self {
        Self {
            repos,
            filter: String::new(),
            input_mode: false,
            sort: SortKey::State,
            desc: false,
            selected: 0,
            detail: true,
            last_error: None,
            refreshed_at: None,
        }
    }

    pub fn replace(&mut self, repos: Vec<RepoRun>) {
        self.repos = repos;
        self.last_error = None;
        self.refreshed_at = Some(Local::now().format("%H:%M:%S").to_string());
    }

    fn visible(&self) -> Vec<RepoRun> {
        let mut rows: Vec<RepoRun> = filter(&self.repos, &self.filter)
            .into_iter()
            .cloned()
            .collect();
        sort_refs(&mut rows, self.sort, self.desc);
        rows
    }

    fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Action {
        if self.input_mode {
            match code {
                KeyCode::Esc | KeyCode::Enter => self.input_mode = false,
                KeyCode::Backspace => {
                    self.filter.pop();
                }
                KeyCode::Char(character) if !modifiers.contains(KeyModifiers::CONTROL) => {
                    self.filter.push(character);
                }
                _ => {}
            }
            return Action::None;
        }

        match code {
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Char('r') => return Action::Refresh,
            KeyCode::Char('/') => self.input_mode = true,
            KeyCode::Char('j') | KeyCode::Down => {
                self.selected = self.selected.saturating_add(1)
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1)
            }
            KeyCode::Char('g') | KeyCode::Home => self.selected = 0,
            KeyCode::Char('G') | KeyCode::End => self.selected = usize::MAX,
            KeyCode::Char('d') => self.detail = !self.detail,
            KeyCode::Char('s') => self.sort = self.sort.next(),
            KeyCode::Char('o') => self.desc = !self.desc,
            KeyCode::Char('O') => open_selected(self),
            KeyCode::Char('R') => return Action::Refresh,
            KeyCode::Esc => self.filter.clear(),
            _ => {}
        }
        Action::None
    }
}

enum Action {
    None,
    Quit,
    Refresh,
}

fn open_selected(app: &App) {
    let rows = app.visible();
    if let Some(row) = rows.get(app.selected) {
        if let Some(url) = &row.url {
            let _ = Command::new("xdg-open")
                .arg(url)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
}

fn sort_refs(repos: &mut [RepoRun], key: SortKey, desc: bool) {
    sort(repos, key, desc);
}

pub fn run(
    mut app: App,
    interval: Duration,
    mut refresh: impl FnMut() -> Result<Vec<RepoRun>>,
) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    app.refreshed_at = Some(Local::now().format("%H:%M:%S").to_string());
    let result = run_loop(&mut terminal, &mut app, interval, &mut refresh);

    disable_raw_mode().ok();
    execute!(terminal.backend_mut(), LeaveAlternateScreen).ok();
    terminal.show_cursor().ok();
    result
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    app: &mut App,
    interval: Duration,
    refresh: &mut impl FnMut() -> Result<Vec<RepoRun>>,
) -> Result<()> {
    let mut last_refresh = Instant::now();
    loop {
        let rows = app.visible();
        app.selected = app.selected.min(rows.len().saturating_sub(1));
        terminal.draw(|frame| draw(frame, app, &rows))?;

        let timeout = interval
            .checked_sub(last_refresh.elapsed())
            .unwrap_or(Duration::ZERO)
            .min(Duration::from_millis(500));

        if event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    match app.handle_key(key.code, key.modifiers) {
                        Action::Quit => return Ok(()),
                        Action::Refresh => {
                            match refresh() {
                                Ok(repos) => app.replace(repos),
                                Err(err) => app.last_error = Some(err.to_string()),
                            }
                            last_refresh = Instant::now();
                        }
                        Action::None => {}
                    }
                }
            }
        }

        if last_refresh.elapsed() >= interval {
            match refresh() {
                Ok(repos) => app.replace(repos),
                Err(err) => app.last_error = Some(err.to_string()),
            }
            last_refresh = Instant::now();
        }
    }
}

fn draw(frame: &mut ratatui::Frame, app: &App, rows: &[RepoRun]) {
    let area = frame.area();
    let chunks = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(if app.detail { 9 } else { 0 }),
        Constraint::Length(1),
    ])
    .split(area);

    let summary = summarize(&app.repos);
    let mut header = format!(
        "{} repos   FAIL {}   RUN {}   OK {}   none {}",
        summary.total, summary.failure, summary.pending, summary.success, summary.none
    );
    header.push_str(&format!(
        "   sort:{} {}",
        app.sort.label(),
        if app.desc { "▼" } else { "▲" }
    ));
    if app.input_mode {
        header.push_str(&format!("   filter:{}_", app.filter));
    } else if !app.filter.is_empty() {
        header.push_str(&format!("   filter:{}", app.filter));
    }
    if let Some(refreshed) = &app.refreshed_at {
        header.push_str(&format!("   {refreshed}"));
    }
    frame.render_widget(
        Paragraph::new(header).block(Block::default().borders(Borders::ALL)),
        chunks[0],
    );

    let table_rows: Vec<TuiRow> = rows
        .iter()
        .map(|row| {
            let style = match row.state {
                State::Failure => Style::default().fg(Color::Red),
                State::Pending => Style::default().fg(Color::Yellow),
                State::Success => Style::default().fg(Color::Green),
                State::None => Style::default().fg(Color::DarkGray),
            };
            TuiRow::new(vec![
                Cell::from(row.repo.clone()),
                Cell::from(state_label(&row.state)),
                Cell::from(row.workflow.clone().unwrap_or_default()),
                Cell::from(row.updated_at.clone().unwrap_or_default()),
                Cell::from(row.event.clone().unwrap_or_default()),
                Cell::from(row.branch.clone().unwrap_or_default()),
            ])
            .style(style)
        })
        .collect();

    let table = Table::new(
        table_rows,
        [
            Constraint::Length(38),
            Constraint::Length(6),
            Constraint::Length(22),
            Constraint::Length(22),
            Constraint::Length(12),
            Constraint::Length(14),
        ],
    )
    .header(
        TuiRow::new(vec![
            "Repository",
            "State",
            "Workflow",
            "Updated",
            "Event",
            "Branch",
        ])
        .style(Style::default().add_modifier(Modifier::BOLD)),
    )
    .row_highlight_style(Style::default().add_modifier(Modifier::REVERSED))
    .highlight_symbol("> ");

    let mut state = TableState::default();
    if !rows.is_empty() {
        state.select(Some(app.selected));
    }
    frame.render_stateful_widget(table, chunks[1], &mut state);

    if app.detail {
        let detail = rows
            .get(app.selected)
            .map(detail_text)
            .unwrap_or_else(|| "no selection".to_string());
        let detail = match &app.last_error {
            Some(error) => format!("error: {error}\n{detail}"),
            None => detail,
        };
        frame.render_widget(
            Paragraph::new(detail)
                .block(Block::default().borders(Borders::TOP))
                .wrap(Wrap { trim: false }),
            chunks[2],
        );
    }

    frame.render_widget(
        Paragraph::new(
            "q quit  r refresh  / filter  j/k move  g/G top/bottom  s sort  o order  d details  O open run",
        )
        .style(Style::default().add_modifier(Modifier::DIM)),
        chunks[3],
    );
}

fn detail_text(row: &RepoRun) -> String {
    let mut lines = Vec::new();
    lines.push(format!("{}   {}", row.repo, state_label(&row.state)));
    lines.push(format!(
        "workflow: {}   status: {}   conclusion: {}",
        row.workflow.as_deref().unwrap_or("-"),
        row.status.as_deref().unwrap_or("-"),
        row.conclusion.as_deref().unwrap_or("-")
    ));
    lines.push(format!(
        "event: {}   branch: {}   updated: {}",
        row.event.as_deref().unwrap_or("-"),
        row.branch.as_deref().unwrap_or("-"),
        row.updated_at.as_deref().unwrap_or("-")
    ));
    lines.push(format!(
        "url: {}",
        row.url.as_deref().unwrap_or("-")
    ));
    lines.join("\n")
}
