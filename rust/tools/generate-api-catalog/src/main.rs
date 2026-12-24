mod app_registry_spec;
mod catalog_products_spec;
mod commerce_merge;
mod dereference;
mod domain_connect_spec;
mod domains_spec;
mod email_spec;
mod github;
mod graphql;
mod graphql_sdl;
mod hosting_spec;
mod manifest;
mod onboarding_spec;
mod openapi;
mod ref_paths;
mod shopping_spec;
mod spec_normalize;
mod visibility;

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use dereference::{collect_unresolved_refs, load_and_dereference};
use github::{discover_spec_sources, local_spec_sources};
use graphql::synthesize_graphql_domain;
use manifest::load_source_manifest;
use openapi::process_spec;

// ---------------------------------------------------------------------------
// Output manifest types
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
struct ManifestEntry {
    file: String,
    title: String,
    #[serde(rename = "endpointCount")]
    endpoint_count: usize,
    #[serde(rename = "sourceRepo")]
    source_repo: String,
    #[serde(rename = "sourceSha")]
    source_sha: String,
}

#[derive(Debug, Serialize)]
struct CatalogManifest {
    generated: String,
    domains: BTreeMap<String, ManifestEntry>,
}

// ---------------------------------------------------------------------------
// Existing manifest (for SHA-based skip)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ExistingManifestEntry {
    #[serde(default, rename = "sourceRepo")]
    source_repo: Option<String>,
    #[serde(default, rename = "sourceSha")]
    source_sha: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ExistingManifest {
    #[serde(default)]
    domains: BTreeMap<String, ExistingManifestEntry>,
}

fn load_existing_manifest(
    output_dir: &Path,
    partial: bool,
) -> Result<BTreeMap<String, ExistingManifestEntry>> {
    let path = output_dir.join("manifest.json");
    match std::fs::read_to_string(&path) {
        Ok(s) => {
            let m: ExistingManifest =
                serde_json::from_str(&s).context("failed to parse existing manifest.json")?;
            Ok(m.domains)
        }
        Err(e) if partial => {
            bail!("partial mode requires an existing manifest.json but it could not be read: {e}");
        }
        Err(_) => Ok(BTreeMap::new()),
    }
}

// ---------------------------------------------------------------------------
// Stale file removal
// ---------------------------------------------------------------------------

fn remove_stale_json(output_dir: &Path, active: &HashSet<String>) -> Result<()> {
    for entry in std::fs::read_dir(output_dir).context("failed to read output dir")? {
        let entry = entry.context("dir entry error")?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "manifest.json" || !name.ends_with(".json") {
            continue;
        }
        if !active.contains(&name) {
            std::fs::remove_file(entry.path())
                .with_context(|| format!("failed to remove stale {name}"))?;
            eprintln!("Removed stale: {name}");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Output directory resolution
// ---------------------------------------------------------------------------

fn resolve_output_dir() -> PathBuf {
    // CARGO_MANIFEST_DIR resolves to rust/tools/generate-api-catalog at build time
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.join("../../schemas/api")
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

fn main() -> Result<()> {
    let output_dir = resolve_output_dir();
    std::fs::create_dir_all(&output_dir).context("failed to create output dir")?;

    let source_manifest = load_source_manifest()?;
    eprintln!("Discovering specification repositories...");
    let (mut sources, tmpdir) = discover_spec_sources(&source_manifest)?;

    let ct_dir = tmpdir.join("__common-types");
    let common_types: Option<&Path> = if ct_dir.exists() { Some(&ct_dir) } else { None };

    if let Some(domains_source) = sources.iter().find(|s| s.domain == "domains") {
        // The Domain Connect Templates operations share the Domains API host
        // and its generated client, so the client spec needs both sources.
        let domain_connect_source = sources
            .iter()
            .find(|s| s.domain == "domain-connect")
            .context(
                "the domains-client codegen spec also needs the 'domain-connect' source; \
                 include its repository in API_CATALOG_REPOS",
            )?;
        domains_spec::refresh(
            &domains_source.spec_file,
            &domain_connect_source.spec_file,
            common_types,
            &domains_spec::domains_client_oas3_path(),
        )
        .context("failed to refresh domains-client codegen spec")?;
    }
    if let Some(shopping_source) = sources.iter().find(|s| s.domain == "shopping") {
        shopping_spec::refresh(
            &shopping_source.spec_file,
            common_types,
            &shopping_spec::shopping_client_oas3_path(),
        )
        .context("failed to refresh shopping-client codegen spec")?;
    }
    if let Some(hosting_source) = sources.iter().find(|s| s.domain == "hosting") {
        hosting_spec::refresh(
            &hosting_source.spec_file,
            common_types,
            &hosting_spec::hosting_client_oas3_path(),
        )
        .context("failed to refresh hosting-client codegen spec")?;
    }
    if let Some(email_source) = sources.iter().find(|s| s.domain == "email") {
        email_spec::refresh(
            &email_source.spec_file,
            common_types,
            &email_spec::email_client_oas3_path(),
        )
        .context("failed to refresh email-client codegen spec")?;
    }
    if let Some(app_registry_source) = sources.iter().find(|s| s.domain == "app-registry") {
        app_registry_spec::refresh(
            &app_registry_source.spec_file,
            &app_registry_spec::app_registry_client_schema_path(),
        )
        .context("failed to refresh platform-app-client codegen schema")?;
    }

    if let Some(onboarding_source) = sources.iter().find(|s| s.domain == "onboarding") {
        onboarding_spec::refresh(
            &onboarding_source.spec_file,
            common_types,
            &onboarding_spec::onboarding_client_oas3_path(),
        )
        .context("failed to refresh onboarding-client codegen spec")?;
    }

    // `stores` is likewise a normal remote source reused here as
    // progenitor's codegen input for the `commerce-client` crate, together with
    // the one business read it takes from `businesses`.
    if let Some(stores_source) = sources.iter().find(|s| s.domain == "stores") {
        let businesses_source = sources.iter().find(|s| s.domain == "businesses").context(
            "the commerce-client codegen spec also needs the 'businesses' source; \
                 include its repository in API_CATALOG_REPOS",
        )?;
        commerce_merge::refresh(
            &stores_source.spec_file,
            &businesses_source.spec_file,
            common_types,
            &commerce_merge::commerce_client_oas3_path(),
        )
        .context("failed to refresh commerce-client codegen spec")?;
    }

    sources.extend(local_spec_sources(&source_manifest)?);

    if sources.is_empty() {
        bail!("no specification repositories discovered — refusing to overwrite catalog output");
    }

    let is_partial = std::env::var("API_CATALOG_PARTIAL").is_ok_and(|v| v == "1");
    let existing = load_existing_manifest(&output_dir, is_partial)?;

    // In partial mode, start from the existing manifest so untouched domains
    // are preserved. Full runs start fresh and remove stale files at the end.
    let mut manifest = CatalogManifest {
        generated: chrono::Utc::now().to_rfc3339(),
        domains: if is_partial {
            existing
                .iter()
                .map(|(k, v)| {
                    let out_path = output_dir.join(format!("{k}.json"));
                    let (title, ep_count) = std::fs::read_to_string(&out_path)
                        .ok()
                        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                        .map(|val| {
                            let t = val["title"].as_str().unwrap_or_default().to_owned();
                            let c = val["endpoints"].as_array().map(|a| a.len()).unwrap_or(0);
                            (t, c)
                        })
                        .unwrap_or_default();
                    (
                        k.clone(),
                        ManifestEntry {
                            file: format!("{k}.json"),
                            title,
                            endpoint_count: ep_count,
                            source_repo: v.source_repo.clone().unwrap_or_default(),
                            source_sha: v.source_sha.clone().unwrap_or_default(),
                        },
                    )
                })
                .collect()
        } else {
            BTreeMap::new()
        },
    };
    let mut active_files: HashSet<String> = HashSet::new();
    let mut total_endpoints = 0usize;
    let mut skipped = 0usize;

    for source in sources.iter().filter(|source| source.catalog) {
        let filename = format!("{}.json", source.domain);

        if let Some(prev) = existing.get(&source.domain)
            && let Some(prev_sha) = &prev.source_sha
        {
            let out_path = output_dir.join(&filename);
            if *prev_sha == source.commit_sha
                && source.commit_sha != "unknown"
                && out_path.exists()
                && let Some(cached) = std::fs::read_to_string(&out_path)
                    .ok()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            {
                let ep_count = cached["endpoints"].as_array().map(|a| a.len()).unwrap_or(0);
                let title = cached["title"].as_str().unwrap_or_default().to_owned();

                eprintln!(
                    "Skipping {} (unchanged at {})...",
                    source.domain,
                    &source.commit_sha[..7.min(source.commit_sha.len())]
                );
                manifest.domains.insert(
                    source.domain.clone(),
                    ManifestEntry {
                        file: filename.clone(),
                        title,
                        endpoint_count: ep_count,
                        source_repo: source.repo_name.clone(),
                        source_sha: source.commit_sha.clone(),
                    },
                );
                total_endpoints += ep_count;
                skipped += 1;
                active_files.insert(filename);
                continue;
            }
        }

        eprintln!(
            "Processing {} ({}/{})...",
            source.domain, source.repo_name, source.spec_version
        );

        let (catalog, mut defs) = if source.graphql_only {
            (
                synthesize_graphql_domain(source, common_types),
                IndexMap::new(),
            )
        } else {
            let (spec, defs) = load_and_dereference(&source.spec_file, common_types)
                .with_context(|| format!("failed to dereference {}", source.repo_name))?;
            let mut unresolved = collect_unresolved_refs(&spec);
            for def_val in defs.values() {
                unresolved.extend(collect_unresolved_refs(def_val));
            }
            unresolved.sort();
            unresolved.dedup();
            if !unresolved.is_empty() {
                bail!(
                    "{} unresolved $ref(s) remain in {} after dereferencing:\n  {}",
                    unresolved.len(),
                    source.repo_name,
                    unresolved.join("\n  ")
                );
            }
            (
                process_spec(spec, &source.domain, &source.spec_file, common_types),
                defs,
            )
        };

        let out_path = output_dir.join(&filename);
        let mut catalog_value =
            serde_json::to_value(&catalog).context("failed to convert catalog to value")?;
        let stranded = visibility::retain_reachable_defs(&catalog_value, &mut defs);
        if stranded > 0 {
            eprintln!("  dropped {stranded} definitions no endpoint references");
        }
        if !defs.is_empty() {
            let defs_map: serde_json::Map<String, Value> = defs.into_iter().collect();
            catalog_value["$defs"] = Value::Object(defs_map);
        }
        let json = serde_json::to_string_pretty(&catalog_value)
            .context("failed to serialize catalog domain")?;
        std::fs::write(&out_path, &json)
            .with_context(|| format!("failed to write {}", out_path.display()))?;

        // The Catalog subgraph's SDL rides on its one REST wrapper operation,
        // so it is vendored from the processed catalog entry rather than from a
        // spec file of its own.
        if source.domain == catalog_products_spec::DOMAIN {
            catalog_products_spec::vendor_sdl(
                &catalog,
                &catalog_products_spec::catalog_products_graphql_path(),
            )
            .context("failed to vendor the catalog-products GraphQL schema")?;
        }

        let ep_count = catalog.endpoints.len();
        eprintln!(
            "  {} endpoints from {} v{}",
            ep_count, catalog.title, catalog.version
        );
        total_endpoints += ep_count;

        manifest.domains.insert(
            source.domain.clone(),
            ManifestEntry {
                file: filename.clone(),
                title: catalog.title,
                endpoint_count: ep_count,
                source_repo: source.repo_name.clone(),
                source_sha: source.commit_sha.clone(),
            },
        );
        active_files.insert(filename);
    }

    // In partial mode, only the targeted domains are regenerated — do not
    // remove files belonging to other domains.
    if !is_partial {
        remove_stale_json(&output_dir, &active_files)?;
    }

    // Write manifest
    let manifest_path = output_dir.join("manifest.json");
    let manifest_json =
        serde_json::to_string_pretty(&manifest).context("failed to serialize manifest")?;
    std::fs::write(&manifest_path, &manifest_json)
        .with_context(|| format!("failed to write {}", manifest_path.display()))?;

    // Cleanup temp dir
    if let Err(e) = std::fs::remove_dir_all(&tmpdir) {
        eprintln!(
            "WARNING: failed to clean up temp dir {}: {e}",
            tmpdir.display()
        );
    }

    if skipped > 0 {
        eprintln!(
            "\nGenerated API catalog: {} domains ({skipped} unchanged), {total_endpoints} endpoints",
            manifest.domains.len()
        );
    } else {
        eprintln!(
            "\nGenerated API catalog: {} domains, {total_endpoints} endpoints",
            manifest.domains.len()
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drift guard: the committed catalog files and `manifest.json` must match the
    /// intentional source-manifest contract, and every domain's endpoint count must
    /// agree between its file and the manifest. Catches accidental drift (a domain
    /// added/removed, a hand-edited catalog, a stale manifest) on every `cargo test`
    /// run — no network or credentials required.
    #[test]
    fn committed_catalog_matches_expected_domains_and_manifest() {
        let dir = resolve_output_dir();
        let source_manifest = load_source_manifest().expect("load source manifest");

        // Domain files present on disk (excluding manifest.json).
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .expect("read schemas/api dir")
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                match n.strip_suffix(".json") {
                    Some(stem) if n != "manifest.json" => Some(stem.to_owned()),
                    _ => None,
                }
            })
            .collect();
        files.sort();

        let expected = source_manifest.expected_domains();

        assert_eq!(
            files, expected,
            "catalog domain files drifted from api-catalog-sources.json"
        );

        // manifest.json must list exactly the same domains...
        let manifest: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("manifest.json")).expect("read manifest.json"),
        )
        .expect("parse manifest.json");
        let domains = manifest["domains"]
            .as_object()
            .expect("manifest.domains is an object");

        let mut manifest_domains: Vec<String> = domains.keys().cloned().collect();
        manifest_domains.sort();
        assert_eq!(
            manifest_domains, expected,
            "manifest.json domains differ from api-catalog-sources.json / catalog files"
        );

        // ...and each domain's endpoint count must match between file and manifest.
        for domain in &expected {
            let catalog: Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{domain}.json")))
                    .unwrap_or_else(|e| panic!("read {domain}.json: {e}")),
            )
            .unwrap_or_else(|e| panic!("parse {domain}.json: {e}"));

            // Fail loudly on a structurally broken file rather than comparing two
            // silent zeros (which would hide a missing endpoints array / count).
            let actual = catalog["endpoints"]
                .as_array()
                .unwrap_or_else(|| panic!("'{domain}.json' has no endpoints array"))
                .len();
            let manifest_count = domains[domain]["endpointCount"]
                .as_u64()
                .unwrap_or_else(|| panic!("manifest.json missing endpointCount for '{domain}'"))
                as usize;
            assert_eq!(
                actual, manifest_count,
                "endpoint-count drift for '{domain}': file has {actual}, manifest says {manifest_count}"
            );
        }
    }

    /// A GraphQL source's committed catalog entry must serve from the host and
    /// path declared in `api-catalog-sources.json`; otherwise `gddy api call`
    /// would send requests to the wrong place.
    #[test]
    fn committed_graphql_catalogs_use_the_declared_endpoint() {
        let dir = resolve_output_dir();
        let source_manifest = load_source_manifest().expect("load source manifest");

        let mut checked = 0;
        for source in source_manifest
            .remote
            .iter()
            .filter(|source| source.endpoint_path.is_some())
        {
            let catalog: Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{}.json", source.domain)))
                    .unwrap_or_else(|e| panic!("read {}.json: {e}", source.domain)),
            )
            .unwrap_or_else(|e| panic!("parse {}.json: {e}", source.domain));

            assert_eq!(
                catalog["baseUrl"].as_str(),
                source.base_url.as_deref(),
                "baseUrl drift for '{}'",
                source.domain
            );
            assert_eq!(
                catalog["endpoints"][0]["path"].as_str(),
                source.endpoint_path.as_deref(),
                "endpoint path drift for '{}'",
                source.domain
            );
            checked += 1;
        }
        assert!(checked > 0, "expected at least one GraphQL catalog source");
    }
}
