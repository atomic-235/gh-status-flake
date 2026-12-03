use gh_status::api::EtagCache;
use gh_status::model::{filter, sort, state_rank, summarize, RepoRun, SortKey, State};
use serde_json::json;

fn runs_body(name: &str, status: &str, conclusion: Option<&str>) -> serde_json::Value {
    json!({
        "total_count": 1,
        "workflow_runs": [{
            "name": name,
            "status": status,
            "conclusion": conclusion,
            "updated_at": "2026-12-03T10:00:00Z",
            "html_url": format!("https://github.com/atomic-235/dotfiles/actions/runs/1"),
            "event": "schedule",
            "head_branch": "main"
        }]
    })
}

#[test]
fn no_runs_is_none() {
    let body = json!({"total_count": 0, "workflow_runs": []});
    let repo = RepoRun::from_actions_runs("atomic-235/dotfiles", false, &body);
    assert_eq!(repo.state, State::None);
    assert_eq!(repo.workflow, None);
    assert_eq!(repo.repo, "atomic-235/dotfiles");
}

#[test]
fn failed_run_is_failure() {
    let repo = RepoRun::from_actions_runs(
        "atomic-235/dotfiles",
        false,
        &runs_body("Lint", "completed", Some("failure")),
    );
    assert_eq!(repo.state, State::Failure);
    assert_eq!(repo.workflow.as_deref(), Some("Lint"));
    assert_eq!(repo.updated_at.as_deref(), Some("2026-12-03T10:00:00Z"));
    assert!(repo.url.is_some());
}

#[test]
fn in_progress_run_is_pending() {
    let repo = RepoRun::from_actions_runs(
        "atomic-235/shared",
        false,
        &runs_body("Lint", "in_progress", None),
    );
    assert_eq!(repo.state, State::Pending);
}

#[test]
fn successful_run_is_success() {
    let repo = RepoRun::from_actions_runs(
        "atomic-235/shared",
        false,
        &runs_body("Lint", "completed", Some("success")),
    );
    assert_eq!(repo.state, State::Success);
}

#[test]
fn neutral_run_is_none_not_failure() {
    let repo = RepoRun::from_actions_runs(
        "atomic-235/shared",
        false,
        &runs_body("Lint", "completed", Some("neutral")),
    );
    assert_eq!(repo.state, State::None);
}

#[test]
fn summary_counts_each_state() {
    let failure = RepoRun::from_actions_runs(
        "a/fail",
        false,
        &runs_body("CI", "completed", Some("failure")),
    );
    let success = RepoRun::from_actions_runs(
        "a/ok",
        false,
        &runs_body("CI", "completed", Some("success")),
    );
    let pending = RepoRun::from_actions_runs("a/wait", false, &runs_body("CI", "queued", None));
    let none = RepoRun::from_actions_runs(
        "a/none",
        false,
        &json!({"total_count": 0, "workflow_runs": []}),
    );

    let summary = summarize(&[failure, success, pending, none]);
    assert_eq!(summary.total, 4);
    assert_eq!(summary.failure, 1);
    assert_eq!(summary.success, 1);
    assert_eq!(summary.pending, 1);
    assert_eq!(summary.none, 1);
}

#[test]
fn filter_is_case_insensitive_substring() {
    let a = RepoRun::from_actions_runs(
        "atomic-235/dotfiles",
        false,
        &runs_body("CI", "completed", Some("success")),
    );
    let b = RepoRun::from_actions_runs(
        "atomic-235/Shared",
        false,
        &runs_body("CI", "completed", Some("failure")),
    );
    let repos = [a, b];
    let hits = filter(&repos, "SHARED");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].repo, "atomic-235/Shared");
}

#[test]
fn sort_puts_failures_first_then_name() {
    let ok = RepoRun::from_actions_runs(
        "a/ok",
        false,
        &runs_body("CI", "completed", Some("success")),
    );
    let fail_b = RepoRun::from_actions_runs(
        "a/b",
        false,
        &runs_body("CI", "completed", Some("failure")),
    );
    let fail_a = RepoRun::from_actions_runs(
        "a/a",
        false,
        &runs_body("CI", "completed", Some("failure")),
    );
    let mut repos = vec![ok, fail_b, fail_a];
    sort(&mut repos, SortKey::State, false);
    assert_eq!(repos[0].repo, "a/a");
    assert_eq!(repos[1].repo, "a/b");
    assert_eq!(repos[2].repo, "a/ok");
}

#[test]
fn state_rank_is_severity_order() {
    assert!(state_rank(&State::Failure) < state_rank(&State::Pending));
    assert!(state_rank(&State::Pending) < state_rank(&State::Success));
    assert!(state_rank(&State::Success) < state_rank(&State::None));
}

#[test]
fn etag_cache_round_trips_body_and_etag() {
    let mut cache = EtagCache::new();
    assert!(cache.body("dotfiles").is_none());
    cache.put("dotfiles", Some("W/\"abc\""), b"{}".to_vec());
    assert_eq!(cache.etag("dotfiles"), Some("W/\"abc\""));
    assert_eq!(cache.body("dotfiles"), Some(&b"{}"[..]));
}

#[test]
fn etag_cache_replaces_entry_on_new_etag() {
    let mut cache = EtagCache::new();
    cache.put("dotfiles", Some("v1"), b"one".to_vec());
    cache.put("dotfiles", Some("v2"), b"two".to_vec());
    assert_eq!(cache.etag("dotfiles"), Some("v2"));
    assert_eq!(cache.body("dotfiles"), Some(&b"two"[..]));
}
