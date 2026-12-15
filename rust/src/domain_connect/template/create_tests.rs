use clap::Parser;
use cli_engine::OutputSchema;
use cli_engine::prompt::{Answer, ScriptedPrompter};
use httpmock::prelude::*;

use super::super::common::test_client;
use super::*;

const VALIDATE_PATH: &str = "/v2/domains/validate-domain-connect-template";
const SUBMIT_PATH: &str = "/v2/domains/submit-domain-connect-template";
const FILE: &str = "acme.com.email.json";
const TWO_RECORDS: &[&str] = &["--add-mx", "value=mail.acme.com", "--add-a", "value=ip"];

#[derive(Parser)]
struct Harness {
    #[command(flatten)]
    args: Args,
}

fn parse(extra: &[&str]) -> Args {
    let base = [
        "create",
        "--provider-id",
        "acme.com",
        "--provider-name",
        "Acme Corp",
        "--service-id",
        "email",
        "--service-name",
        "Acme Email",
    ];
    Harness::try_parse_from(base.iter().chain(extra))
        .expect("arguments parse")
        .args
}

/// A template for acme.com's email service, with the records `flags` add.
fn template(flags: &[&str]) -> Template {
    from_flags(&parse(flags).template).expect("template")
}

fn ready() -> Value {
    json!({ "action": "VALIDATE", "outcome": "READY", "operation": "ADD", "issues": [] })
}

fn submitted() -> Value {
    json!({
        "action": "SUBMIT", "outcome": "SUBMITTED", "operation": "ADD", "issues": [],
        "pullRequest": { "number": 7, "url": "https://example.test/pull/7", "state": "OPEN" }
    })
}

fn refused(action: &str, outcome: &str) -> Value {
    json!({
        "action": action, "outcome": outcome, "operation": "ADD",
        "issues": [{ "code": "SCHEMA", "level": "ERROR", "message": "pointsTo is required",
                     "field": "records[0].pointsTo", "fix": "Add pointsTo" }]
    })
}

/// Answers every request to `path` with `body`.
async fn answers<'a>(
    server: &'a MockServer,
    path: &'static str,
    body: Value,
) -> httpmock::Mock<'a> {
    server
        .mock_async(move |when, then| {
            when.method(POST).path(path);
            then.status(200).json_body(body);
        })
        .await
}

fn no_answers() -> ScriptedPrompter {
    ScriptedPrompter::new([])
}

async fn run(
    template: Template,
    server: &MockServer,
    dir: &Path,
    mode: Mode,
    prompter: &ScriptedPrompter,
) -> cli_engine::Result<CommandResult> {
    let client = test_client(server);
    let run = Run {
        client: &client,
        prompter,
        dir,
        force: false,
        mode,
        show_agent_note: false,
    };
    create(template, &run).await
}

fn written(dir: &Path) -> Value {
    let text = std::fs::read_to_string(dir.join(FILE)).expect("template file exists");
    serde_json::from_str(&text).expect("template file is JSON")
}

fn envelope(err: &cli_engine::CliCoreError) -> cli_engine::Envelope {
    cli_engine::build_error_envelope(err, SYSTEM)
}

fn code_of(err: &cli_engine::CliCoreError) -> String {
    envelope(err)
        .error
        .map(|error| error.code)
        .unwrap_or_default()
}

fn fix_of(err: &cli_engine::CliCoreError) -> String {
    envelope(err).fix.unwrap_or_default()
}

#[test]
fn a_run_that_cannot_ask_needs_confirm_to_submit() {
    // A dry run stays one whatever else is given.
    assert_eq!(mode(true, false, false, false).expect("mode"), Mode::Check);
    assert_eq!(mode(true, true, true, false).expect("mode"), Mode::Check);
    assert_eq!(mode(false, true, false, false).expect("mode"), Mode::Submit);
    assert_eq!(mode(false, true, true, false).expect("mode"), Mode::Submit);
    assert_eq!(mode(false, false, true, false).expect("mode"), Mode::Ask);

    let err = mode(false, false, false, false).expect_err("nothing can ask");
    assert_eq!(code_of(&err), "VALIDATION_ERROR");
    let message = err.to_string();
    assert!(message.contains("public pull request"), "{message}");
    assert!(message.contains("cannot be undone"), "{message}");
    assert!(!message.contains("AI assistants:"), "{message}");
    let fix = fix_of(&err);
    assert!(fix.contains("--confirm"), "{fix}");
    assert!(fix.contains("--dry-run"), "{fix}");
    assert!(fix.contains("template init"), "{fix}");
}

#[test]
fn only_assistants_are_told_to_get_the_users_confirmation() {
    let for_agent = mode(false, false, false, true).expect_err("nothing can ask");
    assert!(
        for_agent.to_string().contains(CONFIRMATION_NOTE),
        "{for_agent}"
    );
    assert!(CONFIRMATION_NOTE.starts_with("AI assistants:"));
    assert!(CONFIRMATION_NOTE.contains("explicit confirmation"));
}

#[test]
fn the_question_says_what_is_about_to_be_published() {
    let two = question(
        Path::new("/work/acme.com.email.json"),
        &template(TWO_RECORDS),
    );
    assert_eq!(
        two,
        "acme.com.email.json is saved and ready: provider acme.com, service email, 2 records. \
         Submitting opens a public pull request and registers acme.com to your account, \
         and cannot be undone from the CLI. Submit it now?"
    );
    // The question names the domain itself, not the template's field for it.
    assert!(!two.contains("provider ID"), "{two}");

    let one = question(Path::new(FILE), &template(&["--add-a", "value=ip"]));
    assert!(one.contains("service email, 1 record. "), "{one}");
}

#[tokio::test]
async fn a_confirmed_run_writes_checks_and_submits_the_same_template() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let template = template(TWO_RECORDS);
    // Both requests must carry exactly what the file holds.
    let sent = json!({ "template": serde_json::to_value(&template).expect("json") });
    let checked = server
        .mock_async(|when, then| {
            when.method(POST)
                .path(VALIDATE_PATH)
                .json_body(sent.clone());
            then.status(200).json_body(ready());
        })
        .await;
    let published = server
        .mock_async(|when, then| {
            when.method(POST).path(SUBMIT_PATH).json_body(sent.clone());
            then.status(200).json_body(submitted());
        })
        .await;

    let result = run(template, &server, dir.path(), Mode::Submit, &no_answers())
        .await
        .expect("submitted");

    checked.assert_calls_async(1).await;
    published.assert_calls_async(1).await;
    let file = written(dir.path());
    assert_eq!(sent["template"], file);
    assert_eq!(
        file["syncPubKeyDomain"],
        "domain-attach.api.secureserver.net"
    );

    let data = &result.data;
    assert_eq!(data["fileAction"], "created");
    assert_eq!(data["recordCount"], 2);
    assert_eq!(data["template"], file);
    assert_eq!(data["providerId"], "acme.com");
    assert_eq!(data["serviceId"], "email");
    assert_eq!(data["action"], "SUBMIT");
    assert_eq!(data["outcome"], "SUBMITTED");
    assert_eq!(data["pullRequest"]["url"], "https://example.test/pull/7");
    assert!(
        data["file"]
            .as_str()
            .is_some_and(|file| file.ends_with(FILE)),
        "{data}"
    );
    assert!(!result.metadata.dry_run);

    // What `template submit` adds after a submit comes with it.
    assert!(
        data["message"]
            .as_str()
            .is_some_and(|message| message.contains("ready to use")),
        "{data}"
    );
    assert_eq!(
        data["embed"]["component"],
        "<gd-domain-connect\n  \
         domain=\"your custom domain to connect\"\n  \
         provider-id=\"acme.com\"\n  \
         service-id=\"email\"\n  \
         params='{\"ip\":\"%ip%\"}'>\n\
         </gd-domain-connect>"
    );
    assert_eq!(
        result.metadata.next_actions[0].command,
        "gddy guide domain-connect"
    );
}

#[tokio::test]
async fn a_yes_at_the_prompt_submits() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    answers(&server, VALIDATE_PATH, ready()).await;
    let published = answers(&server, SUBMIT_PATH, submitted()).await;
    let prompter = ScriptedPrompter::new([Answer::Confirm(true)]);

    let result = run(
        template(TWO_RECORDS),
        &server,
        dir.path(),
        Mode::Ask,
        &prompter,
    )
    .await
    .expect("submitted");

    published.assert_calls_async(1).await;
    assert_eq!(result.data["outcome"], "SUBMITTED");
    assert_eq!(prompter.remaining(), 0);
    // Asked once, after the file was written and the template had passed.
    let asked = prompter.transcript();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].starts_with("acme.com.email.json is saved and ready"));
    assert!(asked[0].ends_with("Submit it now?"), "{asked:?}");
}

#[tokio::test]
async fn a_no_at_the_prompt_keeps_the_file_and_submits_nothing() {
    // A blank answer takes the default, which is no.
    for answer in [Answer::Confirm(false), Answer::text("")] {
        let server = MockServer::start_async().await;
        let dir = tempfile::tempdir().expect("tempdir");
        answers(&server, VALIDATE_PATH, ready()).await;
        let published = answers(&server, SUBMIT_PATH, submitted()).await;
        let prompter = ScriptedPrompter::new([answer.clone()]);

        let result = run(
            template(TWO_RECORDS),
            &server,
            dir.path(),
            Mode::Ask,
            &prompter,
        )
        .await
        .expect("kept");

        published.assert_calls_async(0).await;
        assert_eq!(written(dir.path())["providerId"], "acme.com", "{answer:?}");
        let data = &result.data;
        assert_eq!(data["outcome"], "READY");
        assert_eq!(data["fileAction"], "created");
        assert_eq!(data["message"], NOT_SUBMITTED);
        assert!(data.get("pullRequest").is_none(), "{data}");
        assert!(data.get("embed").is_none(), "{data}");
        assert!(!result.metadata.dry_run);

        // The saved file can be submitted later, with the path it was given.
        let actions = &result.metadata.next_actions;
        assert_eq!(actions.len(), 1);
        assert_eq!(
            actions[0].command,
            "gddy domain-connect template submit <file>"
        );
        assert_eq!(
            actions[0].params["file"].value.as_deref(),
            data["file"].as_str()
        );
    }
}

#[tokio::test]
async fn cancelling_the_prompt_submits_nothing_and_keeps_the_file() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    answers(&server, VALIDATE_PATH, ready()).await;
    let published = answers(&server, SUBMIT_PATH, submitted()).await;
    let prompter = ScriptedPrompter::new([Answer::Cancel]);

    let err = run(
        template(TWO_RECORDS),
        &server,
        dir.path(),
        Mode::Ask,
        &prompter,
    )
    .await
    .expect_err("cancelled");

    assert!(err.to_string().contains("cancelled"), "{err}");
    published.assert_calls_async(0).await;
    assert!(dir.path().join(FILE).exists());
}

#[tokio::test]
async fn a_template_that_is_not_ready_is_kept_but_never_submitted() {
    for outcome in ["INVALID", "BLOCKED"] {
        let server = MockServer::start_async().await;
        let dir = tempfile::tempdir().expect("tempdir");
        answers(&server, VALIDATE_PATH, refused("VALIDATE", outcome)).await;
        let published = answers(&server, SUBMIT_PATH, submitted()).await;
        // Nothing may be asked: a yes here must not be able to submit.
        let prompter = ScriptedPrompter::new([Answer::Confirm(true)]);

        let err = run(
            template(TWO_RECORDS),
            &server,
            dir.path(),
            Mode::Ask,
            &prompter,
        )
        .await
        .expect_err("refused");

        published.assert_calls_async(0).await;
        assert_eq!(prompter.remaining(), 1, "{outcome}");
        assert_eq!(code_of(&err), "VALIDATION_ERROR", "{outcome}");
        let message = err.to_string();
        assert!(
            message.contains(&format!("{FILE} was not submitted: {outcome}.")),
            "{message}"
        );
        assert!(
            message.contains("ERROR SCHEMA: pointsTo is required"),
            "{message}"
        );
        assert!(message.contains("fix: Add pointsTo"), "{message}");

        // The file is there to fix, and the next action checks it again.
        let saved = dir.path().join(FILE);
        assert!(saved.exists(), "{outcome}");
        let envelope = envelope(&err);
        assert_eq!(envelope.next_actions.len(), 1, "{outcome}");
        assert_eq!(
            envelope.next_actions[0].command,
            "gddy domain-connect template validate <file>"
        );
        assert_eq!(
            envelope.next_actions[0].params["file"].value.as_deref(),
            saved.to_str()
        );
    }
}

#[tokio::test]
async fn a_refusal_at_the_submit_itself_is_an_error_and_the_file_is_kept() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    answers(&server, VALIDATE_PATH, ready()).await;
    answers(&server, SUBMIT_PATH, refused("SUBMIT", "BLOCKED")).await;

    let err = run(
        template(TWO_RECORDS),
        &server,
        dir.path(),
        Mode::Submit,
        &no_answers(),
    )
    .await
    .expect_err("blocked");

    assert_eq!(code_of(&err), "VALIDATION_ERROR");
    assert!(err.to_string().contains("BLOCKED"), "{err}");
    assert!(
        fix_of(&err).contains("provider ID that is yours"),
        "{}",
        fix_of(&err)
    );
    assert!(dir.path().join(FILE).exists());
}

#[tokio::test]
async fn a_dry_run_checks_the_template_and_writes_and_submits_nothing() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let checked = answers(&server, VALIDATE_PATH, ready()).await;
    let published = answers(&server, SUBMIT_PATH, submitted()).await;

    let result = run(
        template(TWO_RECORDS),
        &server,
        dir.path(),
        Mode::Check,
        &no_answers(),
    )
    .await
    .expect("checked");

    checked.assert_calls_async(1).await;
    published.assert_calls_async(0).await;
    assert!(!dir.path().join(FILE).exists());
    assert!(result.metadata.dry_run);
    let data = &result.data;
    assert_eq!(data["fileAction"], "would create");
    assert_eq!(data["outcome"], "READY");
    assert_eq!(data["recordCount"], 2);
    assert_eq!(data["template"]["records"][0]["type"], "A");
    assert!(data.get("message").is_none(), "{data}");
    assert!(data.get("embed").is_none(), "{data}");
    assert!(result.metadata.next_actions.is_empty());
}

#[tokio::test]
async fn a_dry_run_refusal_does_not_point_at_a_file_that_was_never_written() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    answers(&server, VALIDATE_PATH, refused("VALIDATE", "INVALID")).await;

    let err = run(
        template(TWO_RECORDS),
        &server,
        dir.path(),
        Mode::Check,
        &no_answers(),
    )
    .await
    .expect_err("refused");

    assert!(!dir.path().join(FILE).exists());
    let message = err.to_string();
    assert!(
        message.starts_with("The template was not submitted: INVALID."),
        "{message}"
    );
    assert!(!message.contains(FILE), "{message}");
    assert!(
        fix_of(&err).contains("run the command again"),
        "{}",
        fix_of(&err)
    );
    assert!(envelope(&err).next_actions.is_empty());
}

#[tokio::test]
async fn an_existing_file_stops_the_run_before_anything_is_checked() {
    for mode in [Mode::Submit, Mode::Check] {
        let server = MockServer::start_async().await;
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(FILE), "mine").expect("seed file");
        let checked = answers(&server, VALIDATE_PATH, ready()).await;
        let published = answers(&server, SUBMIT_PATH, submitted()).await;

        let err = run(
            template(TWO_RECORDS),
            &server,
            dir.path(),
            mode,
            &no_answers(),
        )
        .await
        .expect_err("refused");

        assert!(
            err.to_string().contains("already exists"),
            "{mode:?}: {err}"
        );
        assert!(fix_of(&err).contains("--force"), "{}", fix_of(&err));
        checked.assert_calls_async(0).await;
        published.assert_calls_async(0).await;
        let kept = std::fs::read_to_string(dir.path().join(FILE)).expect("read");
        assert_eq!(kept, "mine", "{mode:?}");
    }
}

#[tokio::test]
async fn force_replaces_an_existing_file() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join(FILE), "mine").expect("seed file");
    answers(&server, VALIDATE_PATH, ready()).await;
    answers(&server, SUBMIT_PATH, submitted()).await;
    let client = test_client(&server);
    let run = Run {
        client: &client,
        prompter: &no_answers(),
        dir: dir.path(),
        force: parse(&["--force"]).template.force,
        mode: Mode::Submit,
        show_agent_note: false,
    };

    let result = create(template(TWO_RECORDS), &run)
        .await
        .expect("submitted");

    assert_eq!(result.data["fileAction"], "overwritten");
    assert_eq!(written(dir.path())["serviceId"], "email");
}

#[tokio::test]
async fn a_group_id_is_left_out_of_a_one_record_template_with_a_warning() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    answers(&server, VALIDATE_PATH, ready()).await;
    answers(&server, SUBMIT_PATH, submitted()).await;

    let result = run(
        template(&["--add-a", "value=ip", "--group-id", "web"]),
        &server,
        dir.path(),
        Mode::Submit,
        &no_answers(),
    )
    .await
    .expect("submitted");

    assert!(written(dir.path())["records"][0].get("groupId").is_none());
    assert!(
        result.data["template"]["records"][0]
            .get("groupId")
            .is_none()
    );
    assert_eq!(result.metadata.warnings, [GROUP_ID_LEFT_OUT]);
}

#[tokio::test]
async fn a_failed_request_is_an_error_not_a_submit() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    server
        .mock_async(|when, then| {
            when.method(POST).path(VALIDATE_PATH);
            then.status(403)
                .json_body(json!({ "name": "FORBIDDEN", "message": "no" }));
        })
        .await;
    let published = answers(&server, SUBMIT_PATH, submitted()).await;

    let err = run(
        template(TWO_RECORDS),
        &server,
        dir.path(),
        Mode::Submit,
        &no_answers(),
    )
    .await
    .expect_err("forbidden");

    assert!(err.to_string().contains("FORBIDDEN"), "{err}");
    published.assert_calls_async(0).await;
}

#[tokio::test]
async fn every_declared_field_and_view_column_is_in_the_result() {
    let server = MockServer::start_async().await;
    answers(&server, VALIDATE_PATH, ready()).await;
    answers(&server, SUBMIT_PATH, submitted()).await;

    // A submitted result carries every field, the optional ones too.
    let dir = tempfile::tempdir().expect("tempdir");
    let done = run(
        template(TWO_RECORDS),
        &server,
        dir.path(),
        Mode::Submit,
        &no_answers(),
    )
    .await
    .expect("submitted");
    for field in CreateOutput::fields() {
        assert!(done.data.get(field.name).is_some(), "{}", field.name);
    }
    for column in view_columns() {
        assert!(done.data.get(&column.field).is_some(), "{}", column.field);
    }

    // A dry run carries the ones that are not optional, under the same names.
    let dir = tempfile::tempdir().expect("tempdir");
    let preview = run(
        template(TWO_RECORDS),
        &server,
        dir.path(),
        Mode::Check,
        &no_answers(),
    )
    .await
    .expect("checked");
    for field in CreateOutput::fields()
        .iter()
        .filter(|field| !field.optional)
    {
        assert!(preview.data.get(field.name).is_some(), "{}", field.name);
    }
}

#[tokio::test]
async fn the_result_renders_through_the_view() {
    let server = MockServer::start_async().await;
    let dir = tempfile::tempdir().expect("tempdir");
    answers(&server, VALIDATE_PATH, ready()).await;
    answers(&server, SUBMIT_PATH, submitted()).await;
    let result = run(
        template(TWO_RECORDS),
        &server,
        dir.path(),
        Mode::Submit,
        &no_answers(),
    )
    .await
    .expect("submitted");

    let rendered = cli_engine::preview_human_view(&result.data, &view_columns());

    assert!(rendered.contains(FILE), "{rendered}");
    assert!(rendered.contains("File action: created"), "{rendered}");
    assert!(rendered.contains("Records: 2"), "{rendered}");
    assert!(rendered.contains("Outcome: SUBMITTED"), "{rendered}");
    assert!(
        rendered.contains("https://example.test/pull/7"),
        "{rendered}"
    );
    assert!(rendered.contains("Embed:\n  Script: <script"), "{rendered}");
    // The whole template is in the JSON output, not in the summary.
    assert!(!rendered.contains("providerName"), "{rendered}");
}

#[test]
fn create_takes_the_flags_of_init_and_asks_for_nothing_optional() {
    let args = parse(&[
        "--add-txt",
        "data=v=spf1 include:_spf.acme.com ~all",
        "--sync-pub-key-domain",
        "keys.acme.com",
        "--force",
        "--confirm",
    ]);
    assert!(args.confirm);
    assert!(args.template.force);
    let template = from_flags(&args.template).expect("template");
    assert_eq!(template.sync_pub_key_domain, "keys.acme.com");
    assert_eq!(template.records.len(), 1);
    assert!(!parse(&[]).confirm, "confirm is never the default");

    // The identity flags are required, so the engine asks for a missing one.
    let err = Harness::try_parse_from(["create", "--provider-id", "acme.com"])
        .err()
        .expect("missing names are refused");
    let message = err.to_string();
    assert!(message.contains("--provider-name"), "{message}");
    assert!(message.contains("--service-id"), "{message}");
    assert!(message.contains("--service-name"), "{message}");
    assert!(!message.contains("--confirm"), "{message}");

    let spec = command().spec;
    assert!(spec.prompted_args.is_empty(), "{:?}", spec.prompted_args);
}

#[test]
fn create_handles_dry_run_itself_and_asks_for_both_permissions() {
    let meta = command().spec.metadata();
    assert!(meta.dry_run_prompt);
    assert!(meta.handles_dry_run);
    assert_eq!(
        meta.scopes,
        [DOMAIN_CONNECT_TEMPLATE_READ, DOMAIN_CONNECT_TEMPLATE_WRITE]
    );
}

#[test]
fn help_and_the_guide_tell_assistants_to_confirm_first() {
    let long = command().spec.long.unwrap_or_default();
    assert!(long.contains(CONFIRMATION_NOTE), "{long}");
    assert!(long.contains("--dry-run"), "{long}");

    // The guide repeats the note word for word, so the two cannot drift.
    let guide = include_str!("../guides/domain-connect.md");
    assert!(guide.contains(CONFIRMATION_NOTE), "{guide}");
    assert!(
        guide.contains("## Create and submit the template in one command"),
        "{guide}"
    );
}
