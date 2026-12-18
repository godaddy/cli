use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use base64::Engine;
use serde::Deserialize;
use serde_json::Value;

use crate::manifest::{CatalogSourceManifest, RemoteCatalogSource};

const GITHUB_ORG: &str = "gdcorp-platform";
const GITHUB_API_BASE: &str = "https://api.github.com";
const GITHUB_PAGE_SIZE: u32 = 100;

// ---------------------------------------------------------------------------
// GitHub discovery
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct GithubRepo {
    name: String,
    clone_url: String,
    archived: bool,
    disabled: bool,
    private: bool,
}

pub(crate) struct SpecSource {
    pub(crate) domain: String,
    pub(crate) repo_name: String,
    pub(crate) spec_file: PathBuf,
    pub(crate) spec_version: String,
    pub(crate) graphql_only: bool,
    pub(crate) catalog: bool,
    /// Where a GraphQL-only source is served; always set when `graphql_only`.
    pub(crate) graphql_base_url: Option<String>,
    pub(crate) graphql_endpoint_path: Option<String>,
    /// Full commit SHA the spec was read from — anchors the generated catalog
    /// JSON to a reproducible point in the source repo.
    pub(crate) commit_sha: String,
}

fn github_client() -> Result<reqwest::blocking::Client> {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::ACCEPT,
        "application/vnd.github+json"
            .parse()
            .expect("valid header value"),
    );
    headers.insert(
        reqwest::header::USER_AGENT,
        "godaddy-cli-api-catalog-generator"
            .parse()
            .expect("valid header value"),
    );
    if let Ok(token) = std::env::var("GITHUB_TOKEN") {
        let token = token.trim().to_owned();
        if !token.is_empty() {
            let auth_value = format!("Bearer {token}").parse().context("invalid token")?;
            headers.insert(reqwest::header::AUTHORIZATION, auth_value);
        }
    }
    reqwest::blocking::Client::builder()
        .default_headers(headers)
        .build()
        .context("failed to build HTTP client")
}

fn list_repos_for_owner_path(
    client: &reqwest::blocking::Client,
    owner_path: &str,
    org: &str,
) -> Result<Vec<GithubRepo>> {
    let mut repos = Vec::new();
    let mut page = 1u32;
    loop {
        let url = format!(
            "{GITHUB_API_BASE}/{owner_path}/{org}/repos?per_page={GITHUB_PAGE_SIZE}&page={page}&type=public&sort=full_name&direction=asc"
        );
        let resp = client
            .get(&url)
            .send()
            .context("GitHub API request failed")?;
        let status = resp.status();
        if status == 404 {
            return Ok(Vec::new());
        }
        if !status.is_success() {
            bail!("GitHub API returned {} for {}", status, url);
        }
        let batch: Vec<GithubRepo> = resp.json().context("failed to parse GitHub repos")?;
        let is_last = batch.len() < GITHUB_PAGE_SIZE as usize;
        repos.extend(batch);
        if is_last {
            break;
        }
        page += 1;
    }
    Ok(repos)
}

fn list_org_repos(client: &reqwest::blocking::Client, org: &str) -> Vec<GithubRepo> {
    match list_repos_for_owner_path(client, "orgs", org) {
        Ok(repos) if !repos.is_empty() => return repos,
        Ok(_) => {}
        Err(e) => eprintln!("WARNING: GitHub orgs API failed: {e}"),
    }
    match list_repos_for_owner_path(client, "users", org) {
        Ok(repos) => repos,
        Err(e) => {
            eprintln!("WARNING: GitHub users API also failed: {e}");
            Vec::new()
        }
    }
}

// ---------------------------------------------------------------------------
// Repo/spec discovery helpers
// ---------------------------------------------------------------------------

fn parse_version_dir(name: &str) -> Option<Vec<u32>> {
    if !name.starts_with('v') {
        return None;
    }
    name[1..]
        .split('.')
        .map(|s| s.parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()
}

fn find_latest_spec_file(repo_dir: &Path) -> Option<(String, PathBuf, bool)> {
    let mut candidates: Vec<(Vec<u32>, String)> = std::fs::read_dir(repo_dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            parse_version_dir(&name).map(|v| (v, name))
        })
        .collect();
    candidates.sort_by(|(a, _), (b, _)| a.cmp(b));

    for (_, version) in candidates.iter().rev() {
        for name in &["openapi.yaml", "openapi.yml", "openapi.json"] {
            for relative_path in [Path::new("schemas").join(name), PathBuf::from(name)] {
                let p = repo_dir.join(version).join(relative_path);
                if p.exists() {
                    return Some((version.clone(), p, false));
                }
            }
        }
        for name in &["graphql/schema.graphql", "schema.graphql"] {
            let p = repo_dir.join(version).join("schemas").join(name);
            if p.exists() {
                return Some((version.clone(), p, true));
            }
        }
    }
    None
}

fn git_auth_config(token: Option<&str>) -> HashMap<String, String> {
    let mut config = HashMap::from([(
        "url.https://github.com/.insteadOf".to_owned(),
        "git@github.com:".to_owned(),
    )]);
    if let Some(token) = token.map(str::trim).filter(|token| !token.is_empty()) {
        let credentials =
            base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"));
        config.insert(
            "http.https://github.com/.extraHeader".to_owned(),
            format!("AUTHORIZATION: basic {credentials}"),
        );
    }
    config
}

fn git_command() -> Command {
    let token = std::env::var("GITHUB_TOKEN").ok();
    let config = git_auth_config(token.as_deref());
    let mut command = Command::new("git");
    command.env("GIT_CONFIG_COUNT", config.len().to_string());
    for (index, (key, value)) in config.into_iter().enumerate() {
        command.env(format!("GIT_CONFIG_KEY_{index}"), key);
        command.env(format!("GIT_CONFIG_VALUE_{index}"), value);
    }
    command
}

fn git_run(args: &[&str]) -> Result<()> {
    let status = git_command()
        .args(args)
        .status()
        .context("failed to run git")?;
    if !status.success() {
        bail!("git {} exited with {}", args.join(" "), status);
    }
    Ok(())
}

fn clone_repo(clone_url: &str, target: &Path, git_ref: Option<&str>) -> Result<()> {
    git_run(&[
        "clone",
        "--depth",
        "1",
        "--recurse-submodules",
        "--shallow-submodules",
        "--quiet",
        clone_url,
        &target.to_string_lossy(),
    ])?;
    if let Some(r) = git_ref {
        git_run(&[
            "-C",
            &target.to_string_lossy(),
            "fetch",
            "--depth",
            "1",
            "origin",
            r,
        ])?;
        git_run(&[
            "-C",
            &target.to_string_lossy(),
            "checkout",
            "--quiet",
            "FETCH_HEAD",
        ])?;
    }
    Ok(())
}

/// Short commit SHA `repo_dir` is checked out at — used as the `spec_version`
/// for a `specPath`-driven source, which (unlike a `-specification` repo's
/// `v{N}` directory) carries no version number of its own; the SHA at least
/// records which commit a vendored spec came from. Falls back to `"HEAD"` if
/// `git` can't resolve it (shouldn't happen against a repo we just cloned).
fn git_short_sha(repo_dir: &Path) -> String {
    git_command()
        .args([
            "-C",
            &repo_dir.to_string_lossy(),
            "rev-parse",
            "--short",
            "HEAD",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "HEAD".to_owned())
}

/// Full commit SHA `repo_dir` is checked out at — anchors the generated
/// catalog output to a reproducible commit in the source repo.
fn git_full_sha(repo_dir: &Path) -> String {
    git_command()
        .args(["-C", &repo_dir.to_string_lossy(), "rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

fn parse_repo_overrides() -> Option<Vec<String>> {
    let raw = std::env::var("API_CATALOG_REPOS").ok()?;
    let repos: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if repos.is_empty() { None } else { Some(repos) }
}

fn parse_repo_ref_overrides() -> HashMap<String, String> {
    let raw = match std::env::var("API_CATALOG_REPO_REFS") {
        Ok(v) => v,
        Err(_) => return HashMap::new(),
    };
    let mut map = HashMap::new();
    for entry in raw.split(',') {
        let entry = entry.trim();
        if let Some(eq) = entry.find('=') {
            let repo = entry[..eq].trim().to_owned();
            let git_ref = entry[eq + 1..].trim().to_owned();
            if !repo.is_empty() && !git_ref.is_empty() {
                map.insert(repo, git_ref);
            }
        }
    }
    map
}

/// A GraphQL schema carries no server URL, so a GraphQL-only source must say
/// where it is served (otherwise the explorer would build calls against an
/// empty host); OpenAPI sources already carry `servers` and must not set it.
fn validate_graphql_endpoint(source: &RemoteCatalogSource, graphql_only: bool) -> Result<()> {
    let repo = &source.repository;
    match (graphql_only, &source.base_url, &source.endpoint_path) {
        (true, Some(_), Some(path)) if path.starts_with('/') => Ok(()),
        (true, Some(_), Some(_)) => {
            bail!("catalog source '{repo}': endpointPath must start with '/'")
        }
        (true, _, _) => bail!(
            "catalog source '{repo}' is a GraphQL schema, so api-catalog-sources.json must set both baseUrl and endpointPath for it"
        ),
        (false, None, None) => Ok(()),
        (false, _, _) => bail!(
            "catalog source '{repo}' is not a GraphQL schema; baseUrl/endpointPath only apply to GraphQL sources"
        ),
    }
}

/// Resolves one `API_CATALOG_REPOS` entry to a declared source. Accepts
/// `org/repository`, or a bare `repository` when exactly one declared source
/// has that name (repository names are only unique within an org).
fn find_override_source<'a>(
    remote: &'a [RemoteCatalogSource],
    entry: &str,
) -> Result<&'a RemoteCatalogSource> {
    let matches: Vec<&RemoteCatalogSource> = remote
        .iter()
        .filter(|source| match entry.split_once('/') {
            Some((org, repository)) => source.org == org && source.repository == repository,
            None => source.repository == entry,
        })
        .collect();
    match matches.as_slice() {
        [source] => Ok(source),
        [] => bail!(
            "API_CATALOG_REPOS contains '{entry}', which is not declared in api-catalog-sources.json"
        ),
        _ => bail!(
            "API_CATALOG_REPOS entry '{entry}' is ambiguous; use org/repository (one of: {})",
            matches
                .iter()
                .map(|source| format!("{}/{}", source.org, source.repository))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Looks up the `API_CATALOG_REPO_REFS` ref for one source. `org/repository`
/// is always honored; the legacy bare `repository` key applies only when no
/// other declared source shares that repository name, so a ref meant for one
/// org can never make another org's same-named repo check out the wrong commit.
fn find_ref_override<'a>(
    remote: &[RemoteCatalogSource],
    ref_overrides: &'a HashMap<String, String>,
    org: &str,
    repository: &str,
) -> Option<&'a str> {
    if let Some(git_ref) = ref_overrides.get(&format!("{org}/{repository}")) {
        return Some(git_ref.as_str());
    }
    let shared = remote
        .iter()
        .filter(|source| source.repository == repository)
        .count()
        > 1;
    if shared {
        return None;
    }
    ref_overrides.get(repository).map(String::as_str)
}

pub(crate) fn discover_spec_sources(
    manifest: &CatalogSourceManifest,
) -> Result<(Vec<SpecSource>, PathBuf)> {
    let client = github_client()?;
    let mut repos_by_org: HashMap<String, Vec<GithubRepo>> = HashMap::new();

    let overrides = parse_repo_overrides();
    let ref_overrides = parse_repo_ref_overrides();
    let selected: Vec<&RemoteCatalogSource> = match overrides {
        Some(repositories) => {
            let selected: Vec<&RemoteCatalogSource> = repositories
                .iter()
                .map(|entry| find_override_source(&manifest.remote, entry))
                .collect::<Result<_>>()?;
            selected
        }
        None => manifest.remote.iter().collect(),
    };

    // Create temp directory
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let tmpdir = std::env::temp_dir().join(format!("godaddy-api-catalog-{timestamp}"));
    std::fs::create_dir_all(&tmpdir).context("failed to create temp dir")?;

    // Clone common-types-specification
    let common_types_dir = tmpdir.join("__common-types");
    let ct_url = format!("https://github.com/{GITHUB_ORG}/common-types-specification.git");
    clone_repo(&ct_url, &common_types_dir, None)
        .context("failed to clone declared common-types specification source")?;

    let mut sources = Vec::new();
    let mut used_domains = HashSet::new();

    for source in selected {
        let repo_name = &source.repository;
        let org = source.org.as_str();
        let repos = repos_by_org
            .entry(org.to_owned())
            .or_insert_with(|| list_org_repos(&client, org));
        let clone_url = if let Some(repo) = repos.iter().find(|r| r.name == *repo_name) {
            if repo.archived || repo.disabled || repo.private {
                bail!("catalog source repository '{repo_name}' is unavailable");
            }
            repo.clone_url.clone()
        } else {
            format!("https://github.com/{org}/{repo_name}.git")
        };
        // Nested under `org` (not just `repo_name`) so two sources named the
        // same repo in different orgs — now possible since `org` is
        // per-source — don't clone into, and clobber, the same temp path.
        let repo_dir = tmpdir.join(org).join(repo_name);
        let git_ref = find_ref_override(&manifest.remote, &ref_overrides, org, repo_name);

        clone_repo(&clone_url, &repo_dir, git_ref)
            .with_context(|| format!("failed to clone declared catalog source '{repo_name}'"))?;

        let commit_sha = git_full_sha(&repo_dir);

        let (version, spec_file, graphql_only) = match &source.spec_path {
            Some(explicit) => {
                let path = repo_dir.join(explicit);
                if !path.exists() {
                    bail!("catalog source '{repo_name}' has no spec file at '{explicit}'");
                }
                let graphql_only = path.extension().and_then(|e| e.to_str()) == Some("graphql");
                (git_short_sha(&repo_dir), path, graphql_only)
            }
            None => find_latest_spec_file(&repo_dir).with_context(|| {
                format!("catalog source '{repo_name}' has no versioned spec file")
            })?,
        };

        validate_graphql_endpoint(source, graphql_only)?;

        let domain = source.domain.clone();
        if !used_domains.insert(domain.clone()) {
            eprintln!("WARNING: duplicate domain '{domain}' from '{repo_name}' — skipping");
            continue;
        }

        sources.push(SpecSource {
            domain,
            repo_name: repo_name.clone(),
            spec_file,
            spec_version: version,
            graphql_only,
            catalog: source.catalog,
            graphql_base_url: source.base_url.clone(),
            graphql_endpoint_path: source.endpoint_path.clone(),
            commit_sha,
        });
    }

    Ok((sources, tmpdir))
}

pub(crate) fn local_spec_sources(manifest: &CatalogSourceManifest) -> Result<Vec<SpecSource>> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let rust_dir = manifest_dir.join("../..");
    let mut sources = Vec::new();
    for source in &manifest.local {
        let spec_file = rust_dir.join(&source.path);
        if !spec_file.exists() {
            bail!("local catalog spec {} not found", spec_file.display());
        }
        let src = std::fs::read_to_string(&spec_file)
            .with_context(|| format!("failed to read {}", spec_file.display()))?;
        let spec = parse_yaml_or_json(&src, &spec_file)?;
        let raw_version = spec
            .get("info")
            .and_then(|i| i.get("version"))
            .and_then(|v| v.as_str())
            .unwrap_or("1.0.0");
        let spec_version = if raw_version.starts_with('v') {
            raw_version.to_owned()
        } else {
            format!("v{raw_version}")
        };
        sources.push(SpecSource {
            domain: source.domain.clone(),
            repo_name: format!("local:{}", source.domain),
            spec_file,
            spec_version,
            graphql_only: false,
            catalog: true,
            graphql_base_url: None,
            graphql_endpoint_path: None,
            commit_sha: "local".to_owned(),
        });
    }
    Ok(sources)
}

// ---------------------------------------------------------------------------
// YAML/JSON parsing
// ---------------------------------------------------------------------------

pub(crate) fn parse_yaml_or_json(src: &str, path: &Path) -> Result<Value> {
    // YAML is a superset of JSON, so this parses both
    let first_err = match from_yaml_str(src) {
        Ok(v) => return Ok(v),
        Err(e) => e,
    };
    // Some spec files authored on macOS use YAML double-quoted strings
    // containing `\.` (a regex dot-escape) which is not a valid YAML 1.2
    // escape sequence.  Retry after normalising `\.` → `\\.` inside
    // double-quoted scalars so the parser accepts it.
    let fixed = fix_yaml_invalid_dot_escapes(src);
    from_yaml_str(&fixed).with_context(|| {
        format!(
            "failed to parse {} (original error: {first_err})",
            path.display()
        )
    })
}

fn from_yaml_str(src: &str) -> Result<Value, serde_saphyr::Error> {
    // Only `true`/`false` are booleans: enum values such as `yes`, `no`, `on`
    // and `off` must stay strings rather than being read as YAML 1.1 booleans.
    let options = serde_saphyr::options! { strict_booleans: true };
    serde_saphyr::from_str_with_options(src, options)
}

/// Replace `\.` with `\\.` inside YAML double-quoted scalars.
/// This handles the common case where regex patterns written for
/// case-insensitive filesystems contain bare `\.` in `"..."` strings.
fn fix_yaml_invalid_dot_escapes(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut in_dq = false;
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        if !in_dq {
            out.push(c);
            if c == '"' {
                in_dq = true;
            }
        } else {
            match c {
                '"' => {
                    out.push(c);
                    in_dq = false;
                }
                '\\' => {
                    if chars.peek() == Some(&'.') {
                        // `\.` → `\\.` (escape the backslash so the dot is literal)
                        out.push_str("\\\\.");
                        chars.next();
                    } else if chars.peek() == Some(&'"') {
                        // `\"` — consume both so the closing quote doesn't end the scalar
                        out.push_str("\\\"");
                        chars.next();
                    } else {
                        out.push(c);
                    }
                }
                _ => out.push(c),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_auth_config_rewrites_ssh_submodules_without_exposing_the_token() {
        let config = git_auth_config(Some("test-token"));

        assert_eq!(
            config.get("url.https://github.com/.insteadOf"),
            Some(&"git@github.com:".to_owned())
        );
        let header = config
            .get("http.https://github.com/.extraHeader")
            .expect("authorization header");
        assert!(header.starts_with("AUTHORIZATION: basic "));
        assert!(!header.contains("test-token"));
    }

    fn parse(src: &str) -> Result<Value> {
        parse_yaml_or_json(src, Path::new("spec.yaml"))
    }

    #[test]
    fn parses_json_and_yaml_to_the_same_value() {
        let from_json = parse(r#"{"openapi": "3.0.0", "paths": {"/a": {"get": {"tags": ["x"]}}}}"#)
            .expect("json");
        let from_yaml =
            parse("openapi: 3.0.0\npaths:\n  /a:\n    get:\n      tags: [x]\n").expect("yaml");

        assert_eq!(from_json, from_yaml);
    }

    #[test]
    fn yaml_1_1_booleans_stay_strings() {
        // Enum values such as `yes`/`no`/`on`/`off` must not become booleans.
        let value = parse("enum: [yes, no, on, off, true]\n").expect("yaml");

        assert_eq!(
            value["enum"],
            serde_json::json!(["yes", "no", "on", "off", true])
        );
    }

    #[test]
    fn merge_keys_are_expanded() {
        let value = parse("base: &b {a: 1}\nuses:\n  <<: *b\n  c: 2\n").expect("yaml");

        assert_eq!(value["uses"], serde_json::json!({"a": 1, "c": 2}));
    }

    #[test]
    fn regex_dot_escape_in_double_quoted_scalar_is_tolerated() {
        let value = parse("pattern: \"^a\\.b$\"\n").expect("yaml with \\. escape");

        assert_eq!(value["pattern"], serde_json::json!("^a\\.b$"));
    }

    #[test]
    fn invalid_yaml_reports_the_path() {
        let err = parse("a: [unterminated\n").expect_err("invalid yaml");

        assert!(err.to_string().contains("spec.yaml"));
    }

    fn source(org: &str, repository: &str) -> RemoteCatalogSource {
        RemoteCatalogSource {
            domain: repository.to_owned(),
            repository: repository.to_owned(),
            catalog: true,
            org: org.to_owned(),
            spec_path: None,
            base_url: None,
            endpoint_path: None,
        }
    }

    #[test]
    fn graphql_sources_must_declare_where_they_are_served() {
        let mut graphql = source("org-a", "gql");
        assert!(validate_graphql_endpoint(&graphql, true).is_err());

        graphql.base_url = Some("https://api.example.com".to_owned());
        assert!(
            validate_graphql_endpoint(&graphql, true).is_err(),
            "endpointPath is required too"
        );

        graphql.endpoint_path = Some("graphql".to_owned());
        assert!(
            validate_graphql_endpoint(&graphql, true).is_err(),
            "endpointPath must be absolute"
        );

        graphql.endpoint_path = Some("/graphql".to_owned());
        validate_graphql_endpoint(&graphql, true).expect("fully specified GraphQL source");
    }

    #[test]
    fn openapi_sources_must_not_set_graphql_endpoint_fields() {
        let mut openapi = source("org-a", "rest");
        validate_graphql_endpoint(&openapi, false).expect("plain OpenAPI source");

        openapi.endpoint_path = Some("/graphql".to_owned());
        assert!(validate_graphql_endpoint(&openapi, false).is_err());
    }

    #[test]
    fn override_resolves_bare_and_org_qualified_names() {
        let remote = [source("org-a", "alpha"), source("org-b", "beta")];

        assert_eq!(
            find_override_source(&remote, "alpha")
                .expect("bare name")
                .org,
            "org-a"
        );
        assert_eq!(
            find_override_source(&remote, "org-b/beta")
                .expect("qualified name")
                .repository,
            "beta"
        );
        assert!(find_override_source(&remote, "org-a/beta").is_err());
        assert!(find_override_source(&remote, "missing").is_err());
    }

    #[test]
    fn override_requires_org_when_a_repository_name_is_shared() {
        let remote = [source("org-a", "shared"), source("org-b", "shared")];

        let error = find_override_source(&remote, "shared")
            .expect_err("bare name is ambiguous")
            .to_string();
        assert!(error.contains("org-a/shared") && error.contains("org-b/shared"));
        assert_eq!(
            find_override_source(&remote, "org-b/shared")
                .expect("qualified name")
                .org,
            "org-b"
        );
    }

    #[test]
    fn bare_ref_override_is_ignored_when_a_repository_name_is_shared() {
        let refs: HashMap<String, String> = [
            ("unique".to_owned(), "v1".to_owned()),
            ("shared".to_owned(), "v2".to_owned()),
            ("org-b/shared".to_owned(), "v3".to_owned()),
        ]
        .into();
        let remote = [
            source("org-a", "unique"),
            source("org-a", "shared"),
            source("org-b", "shared"),
        ];

        assert_eq!(
            find_ref_override(&remote, &refs, "org-a", "unique"),
            Some("v1")
        );
        assert_eq!(
            find_ref_override(&remote, &refs, "org-a", "shared"),
            None,
            "a bare key must not leak onto an ambiguous repository name"
        );
        assert_eq!(
            find_ref_override(&remote, &refs, "org-b", "shared"),
            Some("v3")
        );
    }
}
