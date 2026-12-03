use serde_json::Value;
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Failure,
    Pending,
    Success,
    None,
}

#[derive(Debug, Clone)]
pub struct RepoRun {
    pub repo: String,
    pub private: bool,
    pub workflow: Option<String>,
    pub state: State,
    pub conclusion: Option<String>,
    pub status: Option<String>,
    pub updated_at: Option<String>,
    pub url: Option<String>,
    pub event: Option<String>,
    pub branch: Option<String>,
}

impl RepoRun {
    pub fn empty(repo: &str, private: bool) -> Self {
        Self {
            repo: repo.to_string(),
            private,
            workflow: None,
            state: State::None,
            conclusion: None,
            status: None,
            updated_at: None,
            url: None,
            event: None,
            branch: None,
        }
    }

    pub fn from_actions_runs(repo: &str, private: bool, body: &Value) -> Self {
        let Some(run) = body["workflow_runs"]
            .as_array()
            .and_then(|runs| runs.first())
        else {
            return Self::empty(repo, private);
        };

        let status = run["status"].as_str().map(str::to_string);
        let conclusion = run["conclusion"].as_str().map(str::to_string);
        let state = match (status.as_deref(), conclusion.as_deref()) {
            (Some("completed"), Some("success")) => State::Success,
            (
                Some("completed"),
                Some(
                    "failure" | "timed_out" | "cancelled" | "action_required"
                    | "startup_failure",
                ),
            ) => State::Failure,
            (Some("completed"), _) => State::None,
            (Some(_), _) => State::Pending,
            (None, _) => State::None,
        };

        Self {
            repo: repo.to_string(),
            private,
            workflow: run["name"].as_str().map(str::to_string),
            state,
            conclusion,
            status,
            updated_at: run["updated_at"].as_str().map(str::to_string),
            url: run["html_url"].as_str().map(str::to_string),
            event: run["event"].as_str().map(str::to_string),
            branch: run["head_branch"].as_str().map(str::to_string),
        }
    }
}

pub fn state_rank(state: &State) -> u8 {
    match state {
        State::Failure => 0,
        State::Pending => 1,
        State::Success => 2,
        State::None => 3,
    }
}

pub fn state_label(state: &State) -> &'static str {
    match state {
        State::Failure => "FAIL",
        State::Pending => "RUN",
        State::Success => "OK",
        State::None => "-",
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub total: usize,
    pub failure: usize,
    pub pending: usize,
    pub success: usize,
    pub none: usize,
}

pub fn summarize(repos: &[RepoRun]) -> Summary {
    let mut summary = Summary {
        total: repos.len(),
        ..Summary::default()
    };
    for repo in repos {
        match repo.state {
            State::Failure => summary.failure += 1,
            State::Pending => summary.pending += 1,
            State::Success => summary.success += 1,
            State::None => summary.none += 1,
        }
    }
    summary
}

pub fn filter<'a>(repos: &'a [RepoRun], needle: &str) -> Vec<&'a RepoRun> {
    let needle = needle.trim().to_lowercase();
    if needle.is_empty() {
        return repos.iter().collect();
    }
    repos
        .iter()
        .filter(|repo| {
            repo.repo.to_lowercase().contains(&needle)
                || repo
                    .workflow
                    .as_deref()
                    .is_some_and(|workflow| workflow.to_lowercase().contains(&needle))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    State,
    Name,
    Updated,
}

impl SortKey {
    pub fn next(self) -> Self {
        match self {
            SortKey::State => SortKey::Name,
            SortKey::Name => SortKey::Updated,
            SortKey::Updated => SortKey::State,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SortKey::State => "state",
            SortKey::Name => "name",
            SortKey::Updated => "updated",
        }
    }
}

pub fn sort(repos: &mut [RepoRun], key: SortKey, desc: bool) {
    repos.sort_by(|a, b| {
        let order = match key {
            SortKey::State => state_rank(&a.state)
                .cmp(&state_rank(&b.state))
                .then_with(|| a.repo.cmp(&b.repo)),
            SortKey::Name => a.repo.cmp(&b.repo),
            SortKey::Updated => a
                .updated_at
                .as_deref()
                .unwrap_or("")
                .cmp(b.updated_at.as_deref().unwrap_or("")),
        };
        if desc && key != SortKey::State {
            order.reverse()
        } else {
            order
        }
    });
}

pub fn worst_state(repos: &[RepoRun]) -> State {
    repos
        .iter()
        .map(|repo| repo.state)
        .min_by_key(|state| state_rank(state))
        .unwrap_or(State::None)
}

impl PartialOrd for State {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(state_rank(self).cmp(&state_rank(other)))
    }
}
