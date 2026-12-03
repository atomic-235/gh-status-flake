use anyhow::Result;
use clap::Parser;
use gh_status::api::{EtagCache, GitHubClient};
use gh_status::model::{sort, state_label, RepoRun, SortKey};
use gh_status::ui::{self, App};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Parser)]
#[command(name = "gh-status", version, about = "Latest GitHub Actions status for every repository")]
struct Cli {
    /// GitHub user whose repositories to inspect (default: the authenticated user)
    #[arg(long)]
    owner: Option<String>,

    /// Refresh interval in seconds
    #[arg(long, default_value_t = 60)]
    interval: u64,

    /// Print one snapshot and exit
    #[arg(long)]
    once: bool,

    /// Print one JSON snapshot and exit
    #[arg(long)]
    json: bool,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("Error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let client = GitHubClient::new()?;
    let cache = Arc::new(Mutex::new(EtagCache::new()));
    let owner = cli.owner.clone();

    let mut fetch = {
        let client = &client;
        let cache = cache.clone();
        let owner = owner.clone();
        move || client.refresh(owner.as_deref(), cache.clone())
    };

    let mut repos = fetch()?;
    if cli.once || cli.json {
        if cli.json {
            print_json(&repos)?;
        } else {
            print_table(&mut repos);
        }
        return Ok(());
    }

    let app = App::new(repos);
    ui::run(app, Duration::from_secs(cli.interval.max(5)), fetch)
}

fn print_table(repos: &mut [RepoRun]) {
    sort(repos, SortKey::State, false);
    println!(
        "{:<40} {:<6} {:<24} {:<22} {}",
        "REPOSITORY", "STATE", "WORKFLOW", "UPDATED", "EVENT"
    );
    for repo in repos {
        println!(
            "{:<40} {:<6} {:<24} {:<22} {}",
            repo.repo,
            state_label(&repo.state),
            repo.workflow.as_deref().unwrap_or("-"),
            repo.updated_at.as_deref().unwrap_or("-"),
            repo.event.as_deref().unwrap_or("-"),
        );
    }
}

fn print_json(repos: &[RepoRun]) -> Result<()> {
    let items: Vec<_> = repos
        .iter()
        .map(|repo| {
            json!({
                "repo": repo.repo,
                "private": repo.private,
                "state": state_label(&repo.state),
                "workflow": repo.workflow,
                "status": repo.status,
                "conclusion": repo.conclusion,
                "updated_at": repo.updated_at,
                "event": repo.event,
                "branch": repo.branch,
                "url": repo.url,
            })
        })
        .collect();
    println!("{}", serde_json::to_string_pretty(&items)?);
    Ok(())
}
