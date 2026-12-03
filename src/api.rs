use crate::model::RepoRun;
use anyhow::{bail, Context, Result};
use reqwest::blocking::{Client, Response};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, ETAG, IF_NONE_MATCH};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const API: &str = "https://api.github.com";
const USER_AGENT: &str = "gh-status/0.1";
const WORKERS: usize = 8;

pub struct EtagCache {
    entries: HashMap<String, (Option<String>, Vec<u8>)>,
}

impl EtagCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn etag(&self, key: &str) -> Option<&str> {
        self.entries
            .get(key)
            .and_then(|(etag, _)| etag.as_deref())
    }

    pub fn body(&self, key: &str) -> Option<&[u8]> {
        self.entries.get(key).map(|(_, body)| body.as_slice())
    }

    pub fn put(&mut self, key: &str, etag: Option<&str>, body: Vec<u8>) {
        self.entries
            .insert(key.to_string(), (etag.map(str::to_string), body));
    }
}

impl Default for EtagCache {
    fn default() -> Self {
        Self::new()
    }
}

pub struct GitHubClient {
    client: Client,
}

struct RepoEntry {
    full_name: String,
    private: bool,
}

impl GitHubClient {
    pub fn new() -> Result<Self> {
        let token = std::env::var("GH_TOKEN")
            .or_else(|_| std::env::var("GITHUB_TOKEN"))
            .context("GH_TOKEN or GITHUB_TOKEN must be set")?;

        let mut builder = Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(USER_AGENT)
            .no_proxy();
        if let Some(proxy) = proxy_url() {
            builder = builder.proxy(reqwest::Proxy::all(&proxy)?);
        }

        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_str(&format!("Bearer {token}"))?);
        headers.insert(ACCEPT, HeaderValue::from_static("application/vnd.github+json"));

        let client = builder.default_headers(headers).build()?;
        Ok(Self { client })
    }

    pub fn refresh(
        &self,
        owner: Option<&str>,
        cache: Arc<Mutex<EtagCache>>,
    ) -> Result<Vec<RepoRun>> {
        let repos = self.list_repos(owner)?;
        let next = AtomicUsize::new(0);
        let results = Mutex::new(Vec::with_capacity(repos.len()));

        std::thread::scope(|scope| {
            for _ in 0..WORKERS {
                scope.spawn(|| loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(repo) = repos.get(index) else {
                        break;
                    };
                    let run = self
                        .latest_run(repo, &cache)
                        .unwrap_or_else(|_| RepoRun::empty(&repo.full_name, repo.private));
                    if let Ok(mut results) = results.lock() {
                        results.push(run);
                    }
                });
            }
        });

        let mut runs = results.into_inner().unwrap_or_default();
        runs.sort_by(|a, b| a.repo.cmp(&b.repo));
        Ok(runs)
    }

    fn list_repos(&self, owner: Option<&str>) -> Result<Vec<RepoEntry>> {
        let mut repos = Vec::new();
        let mut page = 1;
        loop {
            let url = match owner {
                Some(owner) => format!(
                    "{API}/users/{owner}/repos?per_page=100&page={page}&sort=pushed"
                ),
                None => format!("{API}/user/repos?per_page=100&page={page}&affiliation=owner&sort=pushed"),
            };
            let response = self.client.get(&url).send()?;
            let response = ensure_success(response)?;
            let data: Value = response.json().context("decode repository list")?;
            let page_items = data.as_array().cloned().unwrap_or_default();
            if page_items.is_empty() {
                break;
            }
            for item in &page_items {
                if let Some(full_name) = item["full_name"].as_str() {
                    repos.push(RepoEntry {
                        full_name: full_name.to_string(),
                        private: item["private"].as_bool().unwrap_or(false),
                    });
                }
            }
            if page_items.len() < 100 {
                break;
            }
            page += 1;
        }
        Ok(repos)
    }

    fn latest_run(
        &self,
        repo: &RepoEntry,
        cache: &Arc<Mutex<EtagCache>>,
    ) -> Result<RepoRun> {
        let url = format!(
            "{API}/repos/{}/actions/runs?per_page=1&exclude_pull_requests=true",
            repo.full_name
        );

        let etag = cache
            .lock()
            .ok()
            .and_then(|cache| cache.etag(&repo.full_name).map(str::to_string));

        let mut request = self.client.get(&url);
        if let Some(etag) = &etag {
            request = request.header(IF_NONE_MATCH, etag);
        }
        let response = request.send()?;

        if response.status() == reqwest::StatusCode::NOT_MODIFIED {
            let cached = cache
                .lock()
                .ok()
                .and_then(|cache| cache.body(&repo.full_name).map(<[u8]>::to_vec));
            if let Some(body) = cached {
                let value: Value = serde_json::from_slice(&body)?;
                return Ok(RepoRun::from_actions_runs(
                    &repo.full_name,
                    repo.private,
                    &value,
                ));
            }
            bail!("304 for {} without a cached body", repo.full_name);
        }

        let response = ensure_success(response)?;
        let new_etag = response
            .headers()
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = response.bytes()?.to_vec();
        let value: Value = serde_json::from_slice(&body)?;
        if let Ok(mut cache) = cache.lock() {
            cache.put(&repo.full_name, new_etag.as_deref(), body);
        }
        Ok(RepoRun::from_actions_runs(
            &repo.full_name,
            repo.private,
            &value,
        ))
    }
}

fn ensure_success(response: Response) -> Result<Response> {
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        bail!("GitHub API {status}: {body}");
    }
    Ok(response)
}

fn proxy_url() -> Option<String> {
    for var in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(value) = std::env::var(var) {
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    let port = std::env::var("PROXY_PORT")
        .ok()
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or(20172);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(300))
        .ok()
        .map(|_| format!("http://127.0.0.1:{port}"))
}
