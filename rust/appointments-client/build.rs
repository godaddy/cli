//! Generates the typed Appointments API client from the vendored OpenAPI 3.0 spec.
//!
//! The committed `openapi/appointments.oas3.json` is produced from the
//! appointments-api-gateway OpenAPI export (Phase 1: tenants + bookings).
//! This build step is hermetic and never accesses the network.

use std::{env, fs, path::Path};

use serde_json::{Map, Value};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let spec_path = "openapi/appointments.oas3.json";
    println!("cargo:rerun-if-changed={spec_path}");
    println!("cargo:rerun-if-changed=build.rs");

    let spec_text = fs::read_to_string(spec_path)?;
    let mut spec_json: Value = serde_json::from_str(&spec_text)?;
    patch_spec_for_progenitor(&mut spec_json);
    let spec: openapiv3::OpenAPI = serde_json::from_value(spec_json)?;
    let mut settings = progenitor::GenerationSettings::new();
    settings.with_interface(progenitor::InterfaceStyle::Builder);
    settings.with_derive("schemars::JsonSchema");
    let mut generator = progenitor::Generator::new(&settings);
    let tokens = generator.generate_tokens(&spec)?;
    let ast = syn::parse2(tokens)?;
    fs::write(
        Path::new(&env::var("OUT_DIR")?).join("codegen.rs"),
        prettyplease::unparse(&ast),
    )?;
    Ok(())
}

/// OpenAPI 3.0 ignores keywords that sit beside `$ref`. The vendored Appointments
/// spec marks many `$ref` fields `nullable: true` that way (contact, deletedAt,
/// …). `openapiv3` drops those siblings on parse, so progenitor would generate
/// non-`Option` fields and fail to decode real `null` responses.
///
/// Rewrite each `$ref` + `nullable: true` object into `allOf: [{ $ref }]` with
/// `nullable` preserved so progenitor emits `Option<_>`. Drop validation
/// siblings (`format`, `minLength`, …): beside `allOf` they make typify emit
/// empty enums.
///
/// Also drop `Contact.anyOf`: it forces an untagged enum that rejects common
/// shapes like `{ "email": "…", "phone": null }`. The object `properties` already
/// describe email/phone; write-time “at least one” stays a server concern.
fn patch_spec_for_progenitor(value: &mut Value) {
    rewrite_nullable_refs(value);
    if let Some(Value::Object(contact)) = value.pointer_mut("/components/schemas/Contact") {
        contact.remove("anyOf");
    }
}

fn rewrite_nullable_refs(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if map.get("$ref").is_some() && map.get("nullable") == Some(&Value::Bool(true)) {
                let reference = map.remove("$ref").expect("$ref present");
                const KEEP: &[&str] =
                    &["nullable", "description", "default", "readOnly", "example"];
                map.retain(|k, _| KEEP.contains(&k.as_str()));
                let mut ref_obj = Map::new();
                ref_obj.insert("$ref".to_string(), reference);
                map.insert(
                    "allOf".to_string(),
                    Value::Array(vec![Value::Object(ref_obj)]),
                );
            }
            for child in map.values_mut() {
                rewrite_nullable_refs(child);
            }
        }
        Value::Array(items) => {
            for child in items {
                rewrite_nullable_refs(child);
            }
        }
        _ => {}
    }
}
