#[test]
fn ui_extension_entry_maps_fields_and_target() {
    use crate::config::ExtensionTarget;

    // No targets: `target` is omitted.
    let none = super::ui_extension_entry("Widget", "widget", "src/w.ts", "embed", &[])
        .expect("entry builds");
    assert_eq!(none.name.as_deref(), Some("Widget"));
    assert_eq!(none.handle.as_deref(), Some("widget"));
    assert_eq!(none.type_, "embed");
    assert_eq!(none.source.as_deref(), Some("src/w.ts"));
    assert!(none.target.is_none());

    // Exactly one target: `target` is set to that value.
    let one = super::ui_extension_entry(
        "Widget",
        "widget",
        "src/w.ts",
        "checkout",
        &[ExtensionTarget {
            target: "checkout.block".to_owned(),
        }],
    )
    .expect("entry builds");
    assert_eq!(one.target.as_deref(), Some("checkout.block"));
}

fn placement_only_setting() -> crate::config::SettingConfig {
    crate::config::SettingConfig {
        group: "tax-center".to_owned(),
        slug: "godaddy-tax".to_owned(),
        title: None,
        description: None,
        entry_path: "/settings/godaddy-tax".to_owned(),
        order: None,
        capabilities: vec![],
        icon: None,
        metadata: None,
        presentation_file: None,
        presentation: None,
    }
}

fn boolean_presentation() -> crate::config::settings_form::SettingPresentation {
    use crate::config::settings_form::{
        SettingPresentation, SettingsFormV1Field, SettingsFormV1Presentation, SettingsFormV1Section,
    };
    SettingPresentation::Form(SettingsFormV1Presentation {
        sections: vec![SettingsFormV1Section {
            key: "defaults".to_owned(),
            label: "Defaults".to_owned(),
            description: None,
            visible_when: None,
            fields: vec![SettingsFormV1Field::Boolean {
                key: "autoCalculate".to_owned(),
                label: "Auto-calculate".to_owned(),
                description: None,
                required: false,
                default_value: Some(true),
            }],
        }],
    })
}

fn link_presentation() -> crate::config::settings_form::SettingPresentation {
    use crate::config::settings_form::{SettingPresentation, SettingsLinkV1Presentation};
    SettingPresentation::Link(SettingsLinkV1Presentation {
        label: "Configure PayPal".to_owned(),
        open_mode: "new-window".to_owned(),
    })
}

fn list_group_presentation() -> crate::config::settings_form::SettingPresentation {
    use crate::config::settings_form::{
        ChoiceOption, ListGroupItem, SelectValue, SettingPresentation, SettingsFormV1Field,
        SettingsFormV1Presentation, SettingsFormV1Section,
    };
    SettingPresentation::Form(SettingsFormV1Presentation {
        sections: vec![SettingsFormV1Section {
            key: "rules".to_owned(),
            label: "Rules".to_owned(),
            description: None,
            visible_when: None,
            fields: vec![SettingsFormV1Field::ListGroup {
                key: "rules".to_owned(),
                label: "Rules".to_owned(),
                description: None,
                required: false,
                min_items: None,
                max_items: None,
                item: ListGroupItem {
                    id_field: "id".to_owned(),
                    title_field: None,
                    fields: vec![SettingsFormV1Field::Select {
                        key: "country".to_owned(),
                        label: "Country".to_owned(),
                        description: None,
                        required: true,
                        options: vec![ChoiceOption {
                            value: SelectValue::Str("US".to_owned()),
                            label: "United States".to_owned(),
                            description: None,
                        }],
                        default_value: None,
                    }],
                },
            }],
        }],
    })
}

#[test]
fn setting_entry_rejects_missing_presentation() {
    let err = super::setting_entry(&placement_only_setting(), std::path::Path::new(""))
        .expect_err("missing presentation must be rejected");
    assert!(err.to_string().contains("no presentation"), "{err}");
}

#[test]
fn setting_entry_maps_placement_and_presentation() {
    let mut setting = placement_only_setting();
    setting.presentation = Some(boolean_presentation());
    let entry = super::setting_entry(&setting, std::path::Path::new("")).expect("entry builds");
    assert_eq!(entry.group_slug, "tax-center");
    assert_eq!(entry.app_setting_slug, "godaddy-tax");
    assert_eq!(entry.entry_path, "/settings/godaddy-tax");
    assert_eq!(entry.presentation["type"], "form");
    assert_eq!(entry.presentation["schemaVersion"], "settings-form-v1");
    assert_eq!(
        entry.presentation["sections"][0]["fields"][0]["type"],
        "boolean"
    );
    assert!(
        entry.capabilities.is_none(),
        "empty capabilities should be omitted"
    );
    assert!(entry.icon_name.is_none(), "absent icon should be omitted");
    assert!(
        entry.presentation["sections"][0]
            .get("visibleWhen")
            .is_none(),
        "absent section visibility should be omitted instead of serialized as null"
    );
    assert!(
        entry.presentation["sections"][0]["fields"][0]
            .get("description")
            .is_none(),
        "absent field properties should be omitted instead of serialized as null"
    );
}

#[test]
fn setting_entry_maps_link_placement_and_presentation() {
    let mut setting = crate::config::SettingConfig {
        group: "payment-methods".to_owned(),
        slug: "paypal-payments".to_owned(),
        title: None,
        description: None,
        entry_path: "/settings/paypal".to_owned(),
        order: None,
        capabilities: vec!["read".to_owned(), "open".to_owned()],
        icon: None,
        metadata: None,
        presentation_file: None,
        presentation: None,
    };
    setting.presentation = Some(link_presentation());
    let entry = super::setting_entry(&setting, std::path::Path::new("")).expect("entry builds");
    assert_eq!(entry.group_slug, "payment-methods");
    assert_eq!(entry.app_setting_slug, "paypal-payments");
    assert_eq!(entry.entry_path, "/settings/paypal");
    assert_eq!(entry.presentation["type"], "link");
    assert_eq!(entry.presentation["schemaVersion"], "settings-link-v1");
    assert_eq!(entry.presentation["label"], "Configure PayPal");
    assert_eq!(entry.presentation["openMode"], "new-window");
    assert_eq!(
        entry.capabilities,
        Some(vec!["read".to_owned(), "open".to_owned()])
    );
}

#[test]
fn setting_entry_maps_link_config_capability_and_allowlist() {
    let mut setting = placement_only_setting();
    setting.group = "payment-methods".to_owned();
    setting.slug = "paypal-payments".to_owned();
    setting.entry_path = "/settings/paypal".to_owned();
    setting.capabilities = vec![
        "read".to_owned(),
        "open".to_owned(),
        "config".to_owned(),
        "delete".to_owned(),
    ];
    setting.metadata = Some(serde_json::json!({
        "provider": "paypal",
        "configKeys": ["clientId", "merchantId"]
    }));
    setting.presentation = Some(link_presentation());

    let entry =
        super::setting_entry(&setting, std::path::Path::new("")).expect("config link entry builds");
    assert_eq!(
        entry.capabilities,
        Some(vec![
            "read".to_owned(),
            "open".to_owned(),
            "config".to_owned(),
            "delete".to_owned(),
        ])
    );
    assert_eq!(
        entry.metadata.expect("metadata")["configKeys"],
        serde_json::json!(["clientId", "merchantId"])
    );
}

#[test]
fn setting_entry_rejects_link_with_wrong_capabilities() {
    let mut setting = placement_only_setting();
    setting.entry_path = "/settings/paypal".to_owned();
    setting.capabilities = vec!["read".to_owned(), "write".to_owned()];
    setting.presentation = Some(link_presentation());
    let err = super::setting_entry(&setting, std::path::Path::new(""))
        .expect_err("wrong capabilities must be rejected");
    assert!(
        err.to_string()
            .contains("requires the read and open capabilities"),
        "{err}"
    );
}

#[test]
fn setting_entry_includes_optional_fields_when_present() {
    let mut setting = placement_only_setting();
    setting.presentation = Some(boolean_presentation());
    setting.title = Some("GoDaddy Tax".to_owned());
    setting.description = Some("Tax settings".to_owned());
    setting.order = Some(10);
    setting.capabilities = vec!["read".to_owned(), "write".to_owned()];
    setting.icon = Some(crate::config::SettingIcon {
        name: "percent".to_owned(),
        library: "lucide".to_owned(),
    });
    setting.metadata = Some(serde_json::json!({ "provider": "godaddy-tax" }));
    let entry = super::setting_entry(&setting, std::path::Path::new("")).expect("entry builds");
    assert_eq!(entry.title.as_deref(), Some("GoDaddy Tax"));
    assert_eq!(entry.description.as_deref(), Some("Tax settings"));
    assert_eq!(entry.order, Some(10));
    assert_eq!(
        entry.capabilities,
        Some(vec!["read".to_owned(), "write".to_owned()])
    );
    assert_eq!(entry.icon_name.as_deref(), Some("percent"));
    assert_eq!(entry.icon_library.as_deref(), Some("lucide"));
    assert_eq!(entry.metadata.expect("metadata")["provider"], "godaddy-tax");
}

#[test]
fn setting_entry_omits_absent_list_group_and_choice_option_fields() {
    let mut setting = placement_only_setting();
    setting.presentation = Some(list_group_presentation());

    let entry =
        super::setting_entry(&setting, std::path::Path::new("")).expect("list-group entry builds");
    let list_group = &entry.presentation["sections"][0]["fields"][0];
    assert!(
        list_group.get("minItems").is_none(),
        "absent list-group bounds should be omitted instead of serialized as null"
    );
    assert!(
        list_group["item"].get("titleField").is_none(),
        "absent list-group item properties should be omitted instead of serialized as null"
    );

    let option = &list_group["item"]["fields"][0]["options"][0];
    assert!(
        option.get("description").is_none(),
        "absent choice-option properties should be omitted instead of serialized as null"
    );
}

#[test]
fn setting_entry_resolves_presentation_file_relative_to_manifest_dir() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("presentation.json"),
        serde_json::json!({
            "type": "form",
            "schemaVersion": "settings-form-v1",
            "sections": [{
                "key": "defaults",
                "label": "Defaults",
                "fields": [{
                    "type": "boolean",
                    "key": "autoCalculate",
                    "label": "Auto-calculate",
                    "defaultValue": true,
                }],
            }],
        })
        .to_string(),
    )
    .expect("write presentation fixture");

    let mut setting = placement_only_setting();
    setting.presentation_file = Some("presentation.json".to_owned());
    let via_file = super::setting_entry(&setting, dir.path()).expect("entry builds from file");

    let mut inline = placement_only_setting();
    inline.presentation = Some(boolean_presentation());
    let via_inline =
        super::setting_entry(&inline, std::path::Path::new("")).expect("entry builds inline");

    assert_eq!(via_file.presentation, via_inline.presentation);
}

#[test]
fn setting_entry_rejects_missing_presentation_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut setting = placement_only_setting();
    setting.presentation_file = Some("missing.json".to_owned());
    let err = super::setting_entry(&setting, dir.path())
        .expect_err("missing presentation file must be rejected");
    assert!(err.to_string().contains("could not be read"), "{err}");
}

#[test]
fn setting_entry_rejects_malformed_presentation_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("presentation.json"), "not json").expect("write fixture");
    let mut setting = placement_only_setting();
    setting.presentation_file = Some("presentation.json".to_owned());
    let err =
        super::setting_entry(&setting, dir.path()).expect_err("malformed JSON must be rejected");
    assert!(err.to_string().contains("is invalid"), "{err}");
}

#[test]
fn setting_entry_rejects_wrong_schema_version_in_presentation_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("presentation.json"),
        serde_json::json!({
            "type": "form",
            "schemaVersion": "something-else",
            "sections": [],
        })
        .to_string(),
    )
    .expect("write fixture");
    let mut setting = placement_only_setting();
    setting.presentation_file = Some("presentation.json".to_owned());
    let err = super::setting_entry(&setting, dir.path())
        .expect_err("wrong schemaVersion must be rejected");
    assert!(err.to_string().contains("schemaVersion"), "{err}");
}

#[test]
fn setting_entry_rejects_both_presentation_and_presentation_file() {
    let mut setting = placement_only_setting();
    setting.presentation = Some(boolean_presentation());
    setting.presentation_file = Some("presentation.json".to_owned());
    let err = super::setting_entry(&setting, std::path::Path::new(""))
        .expect_err("both set must be rejected");
    assert!(err.to_string().contains("presentationFile"), "{err}");
}

#[test]
fn load_manifest_returns_none_for_missing_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("godaddy.toml");
    let result = super::load_manifest(&path).expect("missing manifest is not an error");
    assert!(result.is_none());
}

#[test]
fn load_manifest_fails_release_on_parse_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("godaddy.toml");
    std::fs::write(&path, "this = is not [valid toml").expect("write manifest");
    let err = super::load_manifest(&path).expect_err("parse error must fail the release");
    assert!(
        err.to_string().contains("failed to load"),
        "unexpected error: {err}"
    );
}

#[test]
fn load_manifest_fails_release_on_validation_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("godaddy.toml");
    // Parses cleanly; `name` fails Config::validate's pattern check.
    std::fs::write(
        &path,
        r#"
name = "Not Valid!"
client_id = "3fa85f64-5717-4562-b3fc-2c963f66afa6"
version = "1.0.0"
url = "https://example.com"
proxy_url = "https://example.com/proxy"
authorization_scopes = []
"#,
    )
    .expect("write manifest");
    let err = super::load_manifest(&path).expect_err("validation error must fail the release");
    assert!(
        err.to_string().contains("failed to load"),
        "unexpected error: {err}"
    );
}

#[test]
fn build_feature_dependencies_maps_manifest_entries() {
    use platform_app_client::create_release::FeatureDependencyState;
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("godaddy.toml");
    std::fs::write(
        &path,
        r#"
name = "my-app"
client_id = "3fa85f64-5717-4562-b3fc-2c963f66afa6"
version = "1.0.0"
url = "https://example.com"
proxy_url = "https://example.com/proxy"
authorization_scopes = ["openid"]

[[dependencies]]
feature = [
  { name = "automations", state = "ENABLED" },
  { name = "payouts", state = "EXCLUDED" },
]
"#,
    )
    .expect("write manifest");
    let config = super::load_manifest(&path)
        .expect("manifest loads")
        .expect("manifest exists");

    let deps = super::build_feature_dependencies(&config);

    let mapped: Vec<_> = deps.iter().map(|d| (d.name.as_str(), &d.state)).collect();
    assert!(
        matches!(
            mapped.as_slice(),
            [
                ("automations", FeatureDependencyState::ENABLED),
                ("payouts", FeatureDependencyState::EXCLUDED),
            ]
        ),
        "unexpected mapping: {deps:?}"
    );
}

#[test]
fn ui_extension_entry_rejects_multiple_targets() {
    use crate::config::ExtensionTarget;
    let targets = vec![
        ExtensionTarget {
            target: "a".to_owned(),
        },
        ExtensionTarget {
            target: "b".to_owned(),
        },
    ];
    let err = super::ui_extension_entry("Widget", "widget", "src/w.ts", "embed", &targets)
        .expect_err("more than one target must be rejected");
    assert!(
        err.to_string().contains("only one target is supported"),
        "unexpected error: {err}"
    );
}
#[test]
fn explicit_missing_manifest_is_an_error_without_creating_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("missing.toml");
    let error = super::prepare_release(
        &path,
        true,
        "app-id".to_owned(),
        "1.2.3".to_owned(),
        None,
        &cli_engine::FlagPolicy::new(),
    )
    .err()
    .expect("explicit manifest must exist");
    assert!(error.to_string().contains("was not found"), "{error}");
    assert!(!path.exists());
}

#[test]
fn implicit_missing_manifest_preserves_empty_release_and_warning() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("godaddy.toml");
    let prepared = super::prepare_release(
        &path,
        false,
        "app-id".to_owned(),
        "1.2.3".to_owned(),
        Some("requested description".to_owned()),
        &cli_engine::FlagPolicy::new(),
    )
    .expect("legacy missing manifest remains supported");
    assert_eq!(prepared.manifest_path, path);
    assert_eq!(prepared.warnings.len(), 1);
    assert!(prepared.warnings[0].contains("no manifest found"));
    assert_eq!(prepared.input.application_id, "app-id");
    assert_eq!(prepared.input.version, "1.2.3");
    assert_eq!(
        prepared.input.description.as_deref(),
        Some("requested description")
    );
    assert!(prepared.input.actions.expect("actions array").is_empty());
    assert!(
        prepared
            .input
            .subscriptions
            .expect("subscriptions array")
            .is_empty()
    );
    assert!(prepared.input.settings.expect("settings array").is_empty());
    assert!(
        prepared
            .input
            .feature_dependencies
            .expect("feature array")
            .is_empty()
    );
    assert!(prepared.input.ui_extensions.expect("UI array").is_empty());
    assert!(prepared.input.scopes.is_none());
    assert!(prepared.input.application_dependencies.is_none());
    assert!(prepared.input.mcp_servers.is_none());
    assert!(prepared.input.native_extensions.is_none());
    assert!(!path.exists());
}

fn write_release_fixture(directory: &std::path::Path) -> std::path::PathBuf {
    std::fs::create_dir(directory.join("ui")).expect("presentation directory");
    std::fs::write(
        directory.join("ui/presentation.json"),
        serde_json::json!({
            "type": "form",
            "schemaVersion": "settings-form-v1",
            "sections": [{
                "key": "defaults", "label": "Defaults",
                "fields": [{ "key": "autoCalculate", "type": "boolean",
                    "label": "Auto-calculate", "required": false, "defaultValue": true }]
            }]
        })
        .to_string(),
    )
    .expect("presentation");
    let path = directory.join("release.toml");
    std::fs::write(
        &path,
        r#"
name = "my-app"
client_id = "3fa85f64-5717-4562-b3fc-2c963f66afa6"
version = "1.0.0"
url = "https://example.com"
proxy_url = "https://example.com/proxy"
authorization_scopes = ["openid"]
[[actions]]
name = "commerce.taxes.calculate"
url = "/actions/tax"
[[subscriptions.webhook]]
name = "order-events"
events = ["commerce.order.created"]
url = "/webhooks/order"
[[dependencies]]
feature = [{ name = "automations", state = "ENABLED" }]
[[settings]]
group = "tax-center"
slug = "godaddy-tax"
entryPath = "/settings/tax"
capabilities = ["read", "write"]
presentationFile = "ui/presentation.json"
[[extensions.embed]]
name = "Widget"
handle = "widget"
source = "src/widget.ts"
targets = [{ target = "merchant.settings.widget" }]
[native_extension]
support_contact = "support@example.com"
android_package_name = "com.example.app"
"#,
    )
    .expect("manifest");
    path
}

#[test]
fn prepares_capabilities_and_relative_presentations_without_changing_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_release_fixture(dir.path());
    let original = std::fs::read(&path).expect("original manifest");
    let prepared = super::prepare_release(
        &path,
        true,
        "selected-app".to_owned(),
        "2.3.4".to_owned(),
        None,
        &cli_engine::FlagPolicy::new(),
    )
    .expect("complete release input");
    assert!(prepared.warnings.is_empty());
    assert_eq!(prepared.manifest_path, path);
    assert_eq!(prepared.input.application_id, "selected-app");
    assert_eq!(prepared.input.version, "2.3.4");
    assert!(prepared.input.description.is_none());
    let action = &prepared.input.actions.expect("actions")[0];
    assert_eq!(action.name, "commerce.taxes.calculate");
    assert_eq!(action.url, "/actions/tax");
    let webhook = &prepared.input.subscriptions.expect("subscriptions")[0];
    assert_eq!(webhook.events, ["commerce.order.created"]);
    let setting = &prepared.input.settings.expect("settings")[0];
    assert_eq!(setting.entry_path, "/settings/tax");
    assert_eq!(setting.presentation["schemaVersion"], "settings-form-v1");
    assert_eq!(
        setting.presentation["sections"][0]["fields"][0]["defaultValue"],
        true
    );
    let feature = &prepared.input.feature_dependencies.expect("features")[0];
    assert_eq!(feature.name, "automations");
    assert!(matches!(
        feature.state,
        super::FeatureDependencyState::ENABLED
    ));
    assert_eq!(
        prepared.input.ui_extensions.expect("UI extensions").len(),
        1
    );
    // Keep the existing hidden-native flag and omitted-field behavior.
    assert!(prepared.input.native_extensions.is_none());
    assert!(prepared.input.scopes.is_none());
    assert!(prepared.input.application_dependencies.is_none());
    assert!(prepared.input.mcp_servers.is_none());
    assert_eq!(
        std::fs::read(path).expect("manifest after prepare"),
        original
    );
}

#[test]
fn preparation_rejects_hybrid_extensions_when_native_flag_is_visible() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_release_fixture(dir.path());
    let policy = cli_engine::FlagPolicy::new().with_min_stage(cli_engine::Stage::Experimental);
    let error = super::prepare_release(
        &path,
        true,
        "selected-app".to_owned(),
        "2.3.4".to_owned(),
        None,
        &policy,
    )
    .err()
    .expect("visible native and UI extensions cannot mix");
    assert!(
        error.to_string().contains("cannot mix uiExtensions"),
        "{error}"
    );
}
