use std::time::Duration;

use chrono::{DateTime, Utc};
use cli_engine::{CommandContext, CommandResult, NextAction, NextActionParam};
use hosting_client::types::Execution;
use reqwest::StatusCode;
use serde_json::json;
use tokio::time::{Instant, sleep, timeout_at};

use crate::{
    error::GddyError,
    next_action::{next_action, required_value},
    pat,
    scopes::{HOSTING_EXECUTION_EXECUTE, HOSTING_EXECUTION_READ},
};

use super::{
    Action, RUNNER,
    client::{ExecutionClient, Reply},
    errors::{ENABLE_PILOT_ACCESS, ExecutionError},
    output,
    recovery::{self, Account, Request, Resolution, Store, SubmitFailure},
    valid_id,
};

const SUBMIT_BUDGET: Duration = Duration::from_secs(135);
const INITIAL_BACKOFF: Duration = Duration::from_millis(500);
const MAX_BACKOFF: Duration = Duration::from_secs(5);
const RETRY_SAME_SUBMIT: &str =
    "Run the same command with the same inputs, environment and sign-in to recover it.";

pub(super) struct Invocation<'a> {
    pub(super) ctx: &'a CommandContext,
    pub(super) action: Action,
    pub(super) app: &'a str,
    pub(super) wait: Duration,
}

impl Invocation<'_> {
    async fn read_client(&self) -> cli_engine::Result<ExecutionClient> {
        let credential = self
            .ctx
            .credential_with_scopes(&[HOSTING_EXECUTION_READ.to_owned()])
            .await?;
        ExecutionClient::new(self.ctx, credential)
    }

    pub(super) async fn run(
        self,
        body: Execution,
        bytes: &[u8],
        no_wait: bool,
    ) -> cli_engine::Result<CommandResult> {
        let started_at = Utc::now();
        let read = self.read_client().await?;
        if self.ctx.dry_run() {
            self.check_availability(&read).await?;
            return Ok(CommandResult::new(json!({
                "appId": self.app, "site": "live", "runner": RUNNER,
                "action": self.action.key, "command": body.command,
            }))
            .with_dry_run());
        }

        let account = Account::resolve(&read.credential, &read.env)?;
        let request = Request {
            env: &read.env,
            app: self.app,
            body: bytes,
            account,
        };
        let store = Store::open(started_at)?;
        let previous = store.lookup(&request, Utc::now()).await?;
        if let Some(record) = previous.as_ref()
            && let Some(id) = record.accepted_id.as_deref()
        {
            let resume = self.resume_action(id);
            announce(id, &resume).await?;
            store.reported(&request, record.key).await?;
            if no_wait {
                return Ok(accepted_result(id, None, resume));
            }
            return self
                .wait_for_run(&read, id, None, Duration::ZERO, false)
                .await;
        }
        if previous.is_none() {
            self.check_availability(&read).await?;
        }

        if read.credential.provider == pat::PROVIDER {
            return Err(
                GddyError::auth("Sign in with OAuth to run this WordPress command.")
                    .with_fix("Unset GDDY_PAT and any environment-specific GDDY_PAT variable, then run gddy auth login in the same environment.")
                    .into(),
            );
        }
        let credential = self
            .ctx
            .credential_with_scopes(&[HOSTING_EXECUTION_EXECUTE.to_owned()])
            .await?;
        let execute = ExecutionClient::new(self.ctx, credential)?;
        if execute.env.name != read.env.name
            || execute.env.api_url != read.env.api_url
            || Account::resolve(&execute.credential, &execute.env)? != request.account
        {
            return Err(recovery::account_changed().into());
        }
        let expected_key = previous.map(|record| record.key);
        let (id, key, reply) = self
            .submit(&execute, &store, &request, &body, expected_key)
            .await?;
        let resume = self.resume_action(&id);
        announce(&id, &resume).await?;
        store.reported(&request, key).await?;
        if no_wait {
            return Ok(accepted_result(
                &id,
                reply.as_ref().map(|r| &r.data),
                resume,
            ));
        }
        let delay = reply
            .as_ref()
            .and_then(Reply::retry_after)
            .unwrap_or(INITIAL_BACKOFF);
        // Step-up includes the command's declared read scope. The token used
        // for discovery can expire while the user completes browser consent.
        self.wait_for_run(&execute, &id, reply.map(|r| r.data), delay, false)
            .await
    }

    pub(super) async fn resume(self, id: &str) -> cli_engine::Result<CommandResult> {
        let read = self.read_client().await?;
        self.wait_for_run(&read, id, None, Duration::ZERO, true)
            .await
    }

    pub(super) async fn resolve_recovery(
        self,
        id: Option<&str>,
        bytes: &[u8],
    ) -> cli_engine::Result<CommandResult> {
        let store = Store::open(Utc::now())?;
        let read = self.read_client().await?;
        let request = Request {
            env: &read.env,
            app: self.app,
            body: bytes,
            account: Account::resolve(&read.credential, &read.env)?,
        };
        let Some(id) = id else {
            store
                .resolve_expired(&request, Resolution::NoRun, Utc::now)
                .await?;
            return Ok(CommandResult::new(json!({"recoveryResolved": true})));
        };
        let key = store.expired_key(&request, Utc::now()).await?;
        let reply = read
            .get(self.app, id)
            .await
            .map_err(|error| error.named_cli())?;
        let resume = self.resume_action(id);
        self.verify(id, &reply.data, || reply.invalid(), &resume)?;
        if !terminal(&reply.data) {
            return Err(
                GddyError::validation("The original WordPress run is still in progress.")
                    .with_fix("Wait for the original run to finish before resolving recovery.")
                    .with_next_action(resume)
                    .into(),
            );
        }
        let created_at = reply.data.created_at.as_ref()
            .and_then(|timestamp| DateTime::parse_from_rfc3339(&timestamp.0).ok())
            .map(|timestamp| timestamp.to_utc())
            .ok_or_else(|| reply.invalid().cli("hosting")
                .with_fix("This run has no usable creation time. Contact GoDaddy support to verify the original run."))?;
        store
            .resolve_expired(
                &request,
                Resolution::Run {
                    key,
                    id,
                    created_at,
                },
                Utc::now,
            )
            .await?;
        Ok(CommandResult::new(json!({
            "executionId": id, "status": reply.data.status, "recoveryResolved": true,
        })))
    }

    async fn check_availability(&self, client: &ExecutionClient) -> cli_engine::Result<()> {
        let runners = client
            .runners(self.app)
            .await
            .map_err(|error| error.named_cli())?;
        let items = runners
            .data
            .items
            .as_ref()
            .ok_or_else(|| runners.invalid().cli("hosting"))?;
        let supported = items.iter().any(|runner| {
            runner.runner.as_ref().is_some_and(|r| r.0 == RUNNER)
                && runner.accepts_command == Some(true)
                && runner
                    .actions
                    .iter()
                    .flatten()
                    .any(|action| action.key.as_deref() == Some(self.action.key))
        });
        if !supported {
            return Err(unavailable().into());
        }
        Ok(())
    }

    async fn submit(
        &self,
        execute: &ExecutionClient,
        store: &Store,
        request: &Request<'_>,
        body: &Execution,
        mut expected_key: Option<uuid::Uuid>,
    ) -> cli_engine::Result<(String, uuid::Uuid, Option<Reply<Execution>>)> {
        let deadline = Instant::now() + SUBMIT_BUDGET;
        let mut backoff = INITIAL_BACKOFF;
        loop {
            let record = store.claim(request, Utc::now(), expected_key).await?;
            let key = record.key;
            expected_key = Some(key);
            if let Some(id) = record.accepted_id {
                return Ok((id, key, None));
            }
            let expired = !record.can_send(Utc::now());
            if expired || Instant::now() >= deadline {
                if let SubmitFailure::Accepted(id) =
                    store.submit_failure(request, key, true, true).await?
                {
                    return Ok((id, key, None));
                }
                return Err(if expired {
                    recovery::expired()
                } else {
                    unknown_submit("The request timed out.")
                }
                .into());
            }
            let Ok(reply) =
                timeout_at(deadline, execute.submit(self.app, body, &key.to_string())).await
            else {
                if let SubmitFailure::Accepted(id) =
                    store.submit_failure(request, key, false, false).await?
                {
                    return Ok((id, key, None));
                }
                return Err(unknown_submit("The request timed out.").into());
            };
            let error = match reply {
                Ok(reply) => {
                    if let Some(id) = reply.data.execution_id.as_deref().filter(|id| valid_id(id))
                        && self.acceptance_matches(&reply.data)
                    {
                        if let Err(error) = store.accepted(request, key, id).await {
                            announce(id, &self.resume_action(id)).await?;
                            return Err(error.into());
                        }
                        return Ok((id.to_owned(), key, Some(reply)));
                    }
                    reply.invalid()
                }
                Err(error) => error,
            };

            let retryable = retry_submit(&error);
            let delay = error
                .delay
                .filter(|delay| !delay.is_zero())
                .unwrap_or(backoff);
            let retrying = retryable && delay < deadline.saturating_duration_since(Instant::now());
            let refused = definite_refusal(&error);
            let failure = store
                .submit_failure(request, key, refused, retrying)
                .await?;
            let uncertain = match failure {
                SubmitFailure::Accepted(id) => return Ok((id, key, None)),
                SubmitFailure::Unconfirmed => true,
                SubmitFailure::Refused => false,
            };
            if retrying {
                sleep(delay).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
                continue;
            }

            let policy_refused =
                error.status == Some(StatusCode::FORBIDDEN) && error.has_issue("POLICY_REJECTED");
            let mut report = error.named_cli();
            if uncertain {
                let fix = if error.has_issue("IDEMPOTENCY_KEY_MISMATCH") {
                    "Verify the original run before trying again."
                } else if error.account_disabled() {
                    ENABLE_PILOT_ACCESS
                } else {
                    RETRY_SAME_SUBMIT
                };
                report = report.with_fix(format!("An earlier attempt might have run. {fix}"));
            } else if policy_refused {
                report =
                    report.with_fix("Check which WordPress commands are available for this site.");
            } else if error.has_issue("EXECUTION_CONCURRENCY_LIMIT") {
                report = report
                    .with_fix("Wait for the current WordPress run to finish before trying again.");
            }
            let code = if policy_refused { 11 } else { 1 };
            return Err(cli_engine::CliCoreError::with_exit_code(
                code,
                report.into_cli_error(),
            ));
        }
    }

    fn resume_action(&self, id: &str) -> NextAction {
        // An equals sign keeps a hyphen-prefixed ID from looking like a flag.
        let resume_arg = if id.starts_with('-') {
            "--resume=<resume>"
        } else {
            "--resume <resume>"
        };
        let env = &self.ctx.middleware.env;
        // The engine substitutes known parameters verbatim in copyable commands.
        // Only prefill environment names that are safe as shell words.
        let (description, env_param) = if !env.is_empty()
            && env
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            (
                "Continue this WordPress run and get its output",
                required_value(env),
            )
        } else {
            (
                "Replace <env> with the original CLI environment before continuing this WordPress run",
                NextActionParam {
                    required: true,
                    ..Default::default()
                },
            )
        };
        next_action(
            format!(
                "hosting {} {} --app-id <app-id> {resume_arg} --env=<env>",
                self.action.group, self.action.name
            ),
            description,
        )
        .with_param("app-id", required_value(self.app))
        .with_param("resume", required_value(id))
        .with_param("env", env_param)
    }

    fn acceptance_matches(&self, run: &Execution) -> bool {
        run.app_id.as_deref().is_none_or(|app| app == self.app)
            && run
                .action
                .as_deref()
                .is_none_or(|action| action == self.action.key)
            && run.runner.as_ref().is_none_or(|runner| runner.0 == RUNNER)
    }

    fn verify(
        &self,
        id: &str,
        run: &Execution,
        invalid: impl FnOnce() -> ExecutionError,
        resume: &NextAction,
    ) -> Result<(), GddyError> {
        if run.execution_id.as_deref() != Some(id) || run.runner.is_none() || run.action.is_none() {
            return Err(invalid()
                .cli("hosting")
                .with_fix(format!("Resume WordPress run {id}."))
                .with_next_action(resume.clone()));
        }
        if !self.acceptance_matches(run) {
            return Err(GddyError::validation(
                "This run does not match the site and WordPress command.",
            )
            .with_fix("Use the site ID and WordPress command that started the run."));
        }
        Ok(())
    }

    async fn wait_for_run(
        &self,
        read: &ExecutionClient,
        id: &str,
        mut last: Option<Execution>,
        mut delay: Duration,
        mut announce_after_verify: bool,
    ) -> cli_engine::Result<CommandResult> {
        let resume = self.resume_action(id);
        let deadline = Instant::now() + self.wait;
        let mut backoff = INITIAL_BACKOFF;
        loop {
            if let Some(run) = last
                .as_ref()
                .filter(|r| terminal(r) && r.runner.is_some() && r.action.is_some())
            {
                return Ok(self.fetch_streams(read, id, run.clone(), resume).await);
            }
            let poll = timeout_at(deadline, async {
                sleep(delay).await;
                read.get(self.app, id).await
            })
            .await;
            match poll {
                Err(_) if announce_after_verify => {
                    return Err(GddyError::network(
                        "Timed out before confirming this WordPress run.",
                    )
                    .with_fix(format!("Retry --resume with WordPress run {id}."))
                    .with_next_action(resume)
                    .into());
                }
                Err(_) => {
                    output::set_exit(13);
                    return Ok(accepted_result(id, last.as_ref(), resume)
                        .with_warning("The run has not returned a verdict yet."));
                }
                Ok(Ok(reply)) => {
                    self.verify(id, &reply.data, || reply.invalid(), &resume)?;
                    if announce_after_verify {
                        announce(id, &resume).await?;
                        announce_after_verify = false;
                    }
                    delay = backoff;
                    last = Some(reply.data);
                }
                Ok(Err(error)) if retry_poll(&error) => {
                    delay = error
                        .delay
                        .filter(|delay| !delay.is_zero())
                        .unwrap_or(backoff);
                }
                Ok(Err(error)) => {
                    let fix = if error.account_disabled() {
                        format!("{ENABLE_PILOT_ACCESS} Then resume WordPress run {id}.")
                    } else {
                        format!("Resume WordPress run {id}.")
                    };
                    return Err(error
                        .named_cli()
                        .with_fix(fix)
                        .with_next_action(resume)
                        .into());
                }
            }
            backoff = (backoff * 2).min(MAX_BACKOFF);
        }
    }

    async fn fetch_streams(
        &self,
        read: &ExecutionClient,
        id: &str,
        run: Execution,
        resume: NextAction,
    ) -> CommandResult {
        let mut warnings = Vec::new();
        let mut retry_output = false;
        let mut truncated = run.truncated == Some(true);
        let mut streams = [None, None];
        if run.output_available == Some(true) {
            let (stdout, stderr) = tokio::join!(
                read.output(self.app, id, "STDOUT"),
                read.output(self.app, id, "STDERR"),
            );
            for ((stream, slot), reply) in ["STDOUT", "STDERR"]
                .into_iter()
                .zip(&mut streams)
                .zip([stdout, stderr])
            {
                match reply.and_then(|reply| checked_stream(reply, id, stream)) {
                    Ok((text, partial)) => {
                        *slot = Some(text);
                        truncated |= partial;
                    }
                    Err(error)
                        if error.has_issue("OUTPUT_NOT_AVAILABLE")
                            || error.has_issue("OUTPUT_EXPIRED") =>
                    {
                        warnings.push(format!("{stream} is unavailable. {}", error.summary()));
                    }
                    Err(error) => {
                        warnings.push(format!("Could not read {stream}. {}", error.summary()));
                        retry_output = true;
                    }
                }
            }
        } else {
            warnings.push("Captured output is unavailable for this run.".to_owned());
        }
        if truncated {
            warnings.push("Captured output is incomplete.".to_owned());
        }
        output::terminal(
            self.ctx,
            run,
            streams,
            warnings,
            retry_output.then_some(resume),
        )
    }
}

fn checked_stream(
    reply: Reply<hosting_client::types::ExecutionOutput>,
    id: &str,
    stream: &str,
) -> Result<(String, bool), ExecutionError> {
    if reply.data.execution_id.as_deref() != Some(id)
        || reply
            .data
            .stream
            .as_ref()
            .is_none_or(|value| value.0 != stream)
    {
        return Err(reply.invalid());
    }
    let truncated = reply.data.truncated == Some(true);
    let invalid = reply.invalid();
    reply
        .data
        .content
        .map(|text| (text, truncated))
        .ok_or(invalid)
}

fn terminal(run: &Execution) -> bool {
    run.status
        .as_ref()
        .is_some_and(|s| matches!(s.0.as_str(), "COMPLETED" | "FAILED"))
}

fn accepted_result(id: &str, last: Option<&Execution>, resume: NextAction) -> CommandResult {
    CommandResult::new(json!({
        "executionId": id, "status": last.and_then(|r| r.status.as_ref()),
    }))
    .with_next_actions(vec![resume])
}

async fn announce(id: &str, action: &NextAction) -> cli_engine::Result<()> {
    output::announce(id, action).await.map_err(|e| {
        GddyError::unexpected(format!("Could not report accepted WordPress run {id}. {e}"))
            .with_fix(format!("Resume WordPress run {id}."))
            .with_next_action(action.clone())
            .into()
    })
}

fn unavailable() -> GddyError {
    GddyError::new(
        "COMMAND_UNAVAILABLE",
        "This WordPress command is unavailable for the site.",
    )
    .with_fix("Check that this command is available for your Managed WordPress site.")
}

fn unknown_submit(reason: &str) -> GddyError {
    GddyError::network(format!(
        "Could not confirm whether the WordPress run started. {reason}"
    ))
    .with_fix(RETRY_SAME_SUBMIT)
}

fn retry_submit(error: &ExecutionError) -> bool {
    match error.status {
        Some(status) if status.is_success() => true,
        None
        | Some(
            StatusCode::TOO_MANY_REQUESTS
            | StatusCode::INTERNAL_SERVER_ERROR
            | StatusCode::BAD_GATEWAY
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::GATEWAY_TIMEOUT,
        ) => true,
        Some(StatusCode::CONFLICT) => error.has_issue("IDEMPOTENCY_IN_PROGRESS"),
        _ => false,
    }
}

fn definite_refusal(error: &ExecutionError) -> bool {
    match error.status {
        Some(StatusCode::CONFLICT) => error.has_issue("EXECUTION_CONCURRENCY_LIMIT"),
        Some(StatusCode::UNPROCESSABLE_ENTITY) => !error.has_issue("IDEMPOTENCY_KEY_MISMATCH"),
        Some(
            StatusCode::BAD_REQUEST
            | StatusCode::UNAUTHORIZED
            | StatusCode::FORBIDDEN
            | StatusCode::NOT_FOUND
            | StatusCode::TOO_MANY_REQUESTS
            | StatusCode::NOT_IMPLEMENTED,
        ) => true,
        _ => false,
    }
}

fn retry_poll(error: &ExecutionError) -> bool {
    error.status == Some(StatusCode::TOO_MANY_REQUESTS)
        || (error.status == Some(StatusCode::SERVICE_UNAVAILABLE) && error.delay.is_some())
}
