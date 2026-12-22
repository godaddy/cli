//! Regenerates `onboarding-client/openapi/onboarding.oas3.json` — progenitor's
//! codegen source for the typed `onboarding-client` crate — from the
//! Onboarding OpenAPI clone already pulled for the API catalog.
//!
//! Only `createApplication` (`POST /onboarding-applications`) is kept: it is the
//! one operation the CLI calls, to create a sandbox (`mock=true`) business and
//! store without a distributor or payment account (`distributorAgnostic=true`).
//! Paths are left relative, because the CLI reaches the operation on the
//! payments signup host (`signup.payments.<env>/api/v1/commerce`), not on the
//! spec's API gateway server.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Map, Value};

const PATH: &str = "/onboarding-applications";
const METHOD: &str = "post";
const OPERATION_ID: &str = "createApplication";
const HOST: &str = "https://signup.payments.godaddy.com/api/v1/commerce";

pub(crate) fn onboarding_client_oas3_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../onboarding-client/openapi/onboarding.oas3.json")
}

pub(crate) fn refresh(
    spec_path: &Path,
    common_types: Option<&Path>,
    out_path: &Path,
) -> Result<()> {
    let (mut spec, defs) = crate::dereference::load_and_dereference(spec_path, common_types)
        .with_context(|| {
            format!(
                "failed to dereference Onboarding spec {}",
                spec_path.display()
            )
        })?;
    let object = spec
        .as_object_mut()
        .context("Onboarding spec is not a JSON object")?;
    let schemas = object
        .entry("components")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("Onboarding spec components is not an object")?
        .entry("schemas")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("Onboarding spec components.schemas is not an object")?;
    for (name, definition) in defs {
        schemas.insert(name, definition);
    }
    crate::spec_normalize::rewrite_defs_refs(&mut spec);
    crate::spec_normalize::remove_remaining_relative_refs(&mut spec);
    crate::spec_normalize::strip_external_formats(&mut spec, true);

    keep_only_create_application(&mut spec)?;
    crate::spec_normalize::retain_2xx_responses(&mut spec);
    crate::spec_normalize::add_required_response_descriptions(&mut spec);
    crate::spec_normalize::prune_unreferenced_schemas(&mut spec);
    crate::spec_normalize::remove_self_referencing_schemas(&mut spec);
    // Some defaults do not fit their type (`default: []` on a string), which
    // progenitor rejects; others would fill in values the API never sent.
    crate::commerce_merge::strip_property_defaults(&mut spec);
    relax_schemas(&mut spec);

    let object = spec
        .as_object_mut()
        .context("Onboarding spec is not a JSON object")?;
    object.insert("openapi".to_owned(), Value::String("3.0.3".to_owned()));
    object.insert(
        "servers".to_owned(),
        serde_json::json!([{ "url": HOST, "description": "Payments signup host" }]),
    );

    let json = serde_json::to_string_pretty(&spec).context("serialize Onboarding codegen spec")?;
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    std::fs::write(out_path, json).with_context(|| format!("write {}", out_path.display()))?;
    eprintln!("   wrote {}", out_path.display());
    Ok(())
}

/// Drops every path and method except `POST /onboarding-applications`, and
/// pins its operation id so the generated builder reads `create_application`.
fn keep_only_create_application(spec: &mut Value) -> Result<()> {
    let paths = spec
        .get_mut("paths")
        .and_then(Value::as_object_mut)
        .context("Onboarding spec has no paths")?;
    let mut item = paths
        .remove(PATH)
        .with_context(|| format!("Onboarding spec has no {PATH}"))?;
    let mut operation = item
        .as_object_mut()
        .and_then(|item| item.remove(METHOD))
        .with_context(|| format!("Onboarding spec has no POST {PATH}"))?;
    operation["operationId"] = Value::String(OPERATION_ID.to_owned());
    crate::spec_normalize::keep_only_json_content(&mut operation);
    drop_media_examples(&mut operation);
    accept_200_like_201(&mut operation);
    ensure_distributor_agnostic_param(&mut operation);

    let mut kept = Map::new();
    if let Some(parameters) = item.get("parameters") {
        kept.insert("parameters".to_owned(), parameters.clone());
    }
    kept.insert(METHOD.to_owned(), operation);
    paths.clear();
    paths.insert(PATH.to_owned(), Value::Object(kept));
    Ok(())
}

/// Adds the `distributorAgnostic` query parameter when the published Onboarding
/// OpenAPI still omits it. Sandbox create needs it so the new business has no
/// distributor and no payment account.
fn ensure_distributor_agnostic_param(operation: &mut Value) {
    let Some(parameters) = operation
        .as_object_mut()
        .map(|operation| {
            operation
                .entry("parameters")
                .or_insert_with(|| Value::Array(Vec::new()))
        })
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let already_present = parameters.iter().any(|parameter| {
        parameter
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name == "distributorAgnostic")
    });
    if already_present {
        return;
    }
    parameters.push(serde_json::json!({
        "name": "distributorAgnostic",
        "in": "query",
        "description": "When true, create the commerce account without a distributor and without enabling payments",
        "required": false,
        "schema": {
            "type": "boolean",
            "default": false
        }
    }));
}

/// Declares a `200` response identical to the documented `201`. The service
/// answers a completed create with `200`, which a client generated from the
/// spec alone would report as an unexpected response.
fn accept_200_like_201(operation: &mut Value) {
    let Some(responses) = operation
        .get_mut("responses")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    if let Some(created) = responses.get("201").cloned() {
        responses.entry("200").or_insert(created);
    }
}

/// Removes `examples` and `example` from every media type of the operation. The
/// spec's request examples are files of sample payloads that the dereferencer
/// lifts into `components.schemas`, where progenitor rejects them as schemas.
fn drop_media_examples(operation: &mut Value) {
    fn strip(content: &mut Value) {
        for media in content
            .as_object_mut()
            .into_iter()
            .flat_map(|c| c.values_mut())
        {
            if let Some(media) = media.as_object_mut() {
                media.remove("examples");
                media.remove("example");
            }
        }
    }
    if let Some(content) = operation.pointer_mut("/requestBody/content") {
        strip(content);
    }
    if let Some(responses) = operation
        .get_mut("responses")
        .and_then(Value::as_object_mut)
    {
        for content in responses
            .values_mut()
            .filter_map(|response| response.get_mut("content"))
        {
            strip(content);
        }
    }
}

/// Drops `required`, `format` and `pattern` from every component schema. The
/// service fills the applicant's email and customer id from the caller's token,
/// so a request without them is valid although the spec requires `email`; and a
/// response field the service leaves out, or sends in another format, must
/// still deserialize.
fn relax_schemas(spec: &mut Value) {
    fn relax(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.remove("required");
                map.remove("format");
                map.remove("pattern");
                for child in map.values_mut() {
                    relax(child);
                }
            }
            Value::Array(values) => values.iter_mut().for_each(relax),
            _ => {}
        }
    }
    if let Some(schemas) = spec
        .pointer_mut("/components/schemas")
        .and_then(Value::as_object_mut)
    {
        schemas.values_mut().for_each(relax);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_the_create_operation_survives() {
        let mut spec = json!({
            "paths": {
                "/onboarding-applications": {
                    "get": { "operationId": "getOnboardingApplications" },
                    "post": { "operationId": "createOnboardingApplication" }
                },
                "/onboarding-applications/{id}": { "get": {} }
            }
        });
        keep_only_create_application(&mut spec).expect("the operation exists");
        let paths = spec["paths"].as_object().expect("paths");
        assert_eq!(paths.len(), 1);
        let item = paths["/onboarding-applications"]
            .as_object()
            .expect("path item");
        assert!(!item.contains_key("get"));
        assert_eq!(item["post"]["operationId"], "createApplication");
    }

    #[test]
    fn media_examples_are_dropped_but_schemas_kept() {
        let mut operation = json!({
            "requestBody": { "content": { "application/json": {
                "schema": { "$ref": "#/components/schemas/Application" },
                "examples": { "minimal": { "$ref": "#/components/schemas/minimal-request" } }
            } } },
            "responses": { "201": { "content": { "application/json": {
                "schema": { "$ref": "#/components/schemas/Application" },
                "example": {}
            } } } }
        });
        drop_media_examples(&mut operation);
        let request = &operation["requestBody"]["content"]["application/json"];
        assert!(request.get("examples").is_none());
        assert!(request.get("schema").is_some());
        let response = &operation["responses"]["201"]["content"]["application/json"];
        assert!(response.get("example").is_none());
        assert!(response.get("schema").is_some());
    }

    #[test]
    fn a_200_answer_is_declared_like_the_201() {
        let mut operation = json!({ "responses": { "201": { "description": "created" } } });
        accept_200_like_201(&mut operation);
        assert_eq!(operation["responses"]["200"], operation["responses"]["201"]);
    }

    #[test]
    fn distributor_agnostic_is_added_when_the_published_spec_omits_it() {
        let mut operation = json!({
            "parameters": [
                { "name": "mock", "in": "query", "schema": { "type": "boolean" } }
            ]
        });
        ensure_distributor_agnostic_param(&mut operation);
        ensure_distributor_agnostic_param(&mut operation);
        let names: Vec<_> = operation["parameters"]
            .as_array()
            .expect("parameters")
            .iter()
            .filter_map(|parameter| parameter.get("name").and_then(Value::as_str))
            .collect();
        assert_eq!(
            names,
            vec!["mock", "distributorAgnostic"],
            "the parameter is added once"
        );
    }

    #[test]
    fn relaxing_lets_an_applicant_omit_the_email_the_token_supplies() {
        let mut spec = json!({ "components": { "schemas": { "Individual": {
            "type": "object",
            "required": ["email"],
            "properties": {
                "email": { "type": "string", "format": "email" },
                "ip": { "type": "string", "format": "ipv4", "pattern": "^\\d" }
            }
        } } } });
        relax_schemas(&mut spec);
        let individual = &spec["components"]["schemas"]["Individual"];
        assert!(individual.get("required").is_none());
        assert!(individual["properties"]["email"].get("format").is_none());
        assert!(individual["properties"]["ip"].get("pattern").is_none());
    }

    #[test]
    fn a_spec_without_the_operation_is_an_error() {
        let mut spec = json!({ "paths": { "/other": { "get": {} } } });
        assert!(keep_only_create_application(&mut spec).is_err());
    }
}
