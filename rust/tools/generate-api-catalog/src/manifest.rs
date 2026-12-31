use std::collections::HashSet;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

const SOURCE_MANIFEST_JSON: &str = include_str!("../../../api-catalog-sources.json");

// ---------------------------------------------------------------------------
// Source manifest types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct RemoteCatalogSource {
    pub(crate) domain: String,
    pub(crate) repository: String,
    #[serde(default = "default_catalog")]
    pub(crate) catalog: bool,
    #[serde(default = "default_org")]
    pub(crate) org: String,
    #[serde(default, rename = "specPath")]
    pub(crate) spec_path: Option<String>,
    /// Production API host for a GraphQL-only source (OpenAPI specs carry
    /// their own `servers`). Required alongside `endpointPath` for GraphQL.
    #[serde(default, rename = "baseUrl")]
    pub(crate) base_url: Option<String>,
    /// Path of the GraphQL endpoint under `baseUrl`.
    #[serde(default, rename = "endpointPath")]
    pub(crate) endpoint_path: Option<String>,
}

const fn default_catalog() -> bool {
    true
}

fn default_org() -> String {
    "gdcorp-platform".to_owned()
}

#[derive(Debug, Deserialize)]
pub(crate) struct LocalCatalogSource {
    pub(crate) domain: String,
    pub(crate) path: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogSourceManifest {
    version: u32,
    pub(crate) remote: Vec<RemoteCatalogSource>,
    pub(crate) local: Vec<LocalCatalogSource>,
}

impl CatalogSourceManifest {
    pub(crate) fn expected_domains(&self) -> Vec<String> {
        let mut domains: Vec<String> = self
            .remote
            .iter()
            .filter(|source| source.catalog)
            .map(|source| source.domain.clone())
            .chain(self.local.iter().map(|source| source.domain.clone()))
            .collect();
        domains.sort();
        domains
    }
}

pub(crate) fn load_source_manifest() -> Result<CatalogSourceManifest> {
    let manifest: CatalogSourceManifest = serde_json::from_str(SOURCE_MANIFEST_JSON)
        .context("failed to parse api-catalog-sources.json")?;

    if manifest.version != 1 {
        bail!(
            "unsupported api-catalog-sources.json version {}",
            manifest.version
        );
    }
    let expected = manifest.expected_domains();
    let unique: HashSet<&str> = expected.iter().map(String::as_str).collect();
    if unique.len() != expected.len() {
        bail!("api-catalog-sources.json contains duplicate domain names");
    }

    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_manifest_defines_the_reconciled_catalog_domains() {
        let manifest = load_source_manifest().expect("load source manifest");
        let expected = manifest.expected_domains();

        assert!(!expected.is_empty(), "expected at least one catalog domain");
        assert!(
            manifest.remote.len() >= expected.len(),
            "remote sources ({}) must be at least as many as catalog domains ({})",
            manifest.remote.len(),
            expected.len()
        );
        let non_catalog = manifest
            .remote
            .iter()
            .filter(|source| !source.catalog)
            .count();
        assert_eq!(
            manifest.remote.len() - non_catalog,
            expected.len(),
            "catalog domains must equal remote sources minus non-catalog entries"
        );
    }
}
