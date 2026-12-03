# gh-status-flake

TUI for the latest GitHub Actions status of every repository owned by a user.

## Usage

```bash
gh-status                 # TUI, refreshes every 60s
gh-status --once          # one plain-text snapshot
gh-status --json          # one JSON snapshot
gh-status --owner atomic-235 --interval 30
```

Keys: `q` quit, `r` refresh, `/` filter, `j/k` move, `g/G` top/bottom,
`s` cycle sort, `o` reverse, `d` details, `O` open the run in a browser.

Requires `GH_TOKEN` or `GITHUB_TOKEN` (read access to the repos). Standard
`HTTPS_PROXY`/`PROXY_PORT` variables are honoured.

## Efficiency

- One `GET /user/repos` (or `/users/{owner}/repos`) per page.
- One `GET /repos/{owner}/{repo}/actions/runs?per_page=1` per repository,
  parallelised with 8 workers.
- Every run request is conditional (`If-None-Match`); a `304 Not Modified`
  reuses the cached body and does not count against the REST rate limit.
- GraphQL is not used: the schema has no repository-level workflow-run
  connection, and it does not support ETags.

## Nix

```nix
{
  inputs.gh-status-flake.url = "github:atomic-235/gh-status-flake";
  inputs.gh-status-flake.inputs.nixpkgs.follows = "nixpkgs";
}
```

```nix
nixpkgs.overlays = [ inputs.gh-status-flake.overlays.default ];
# pkgs.gh-status
```

Releases are static musl binaries built in CI and published as release assets.
