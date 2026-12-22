# Proposal for Managed WordPress commands in `gddy hosting`

This draft seeks CLI-team agreement on the open questions below. Implementation
starts after proposal approval. The executions contract merged in
[Hosting API spec v1.2.5](https://github.com/gdcorp-platform/hosting.application-lifecycle-specification/pull/15).

## Motivation

Customers on Managed WordPress keep running the same few WP-CLI commands, such
as listing or updating plugins. Today they need SSH and a shell on the site to
do it.

Users can run these tasks on the site's live copy with commands such as
`gddy hosting plugin list`. Each command builds a request for the Hosting
executions API, waits for the verdict, and prints the captured output. If a
task is unavailable for the user's account, the command reports an error.

## Proposed command tree

Each of the seven commands maps to one `WP_CLI` action and takes `--app-id`,
which comes from `gddy hosting app list --app-type MHWP`. The plugin change
commands require one `--plugin <slug>` for submit.

| Command under `gddy hosting` | Action | Additional submit argument |
|---|---|---|
| `plugin list` | `plugin.list` | |
| `plugin update` | `plugin.update` | `--plugin <slug>` |
| `plugin activate` | `plugin.activate` | `--plugin <slug>` |
| `plugin deactivate` | `plugin.deactivate` | `--plugin <slug>` |
| `theme list` | `theme.list` | |
| `core version` | `core.version` | |
| `cache flush` | `cache.flush` | |

New submissions wait by default. `--no-wait` returns the accepted run ID
(`executionId` in JSON) and a resume command. `--wait-timeout <seconds>`
bounds polling for a new or resumed run. `--resume <execution-id>` takes
the place of the submit arguments and conflicts with `--plugin`, `--dry-run`
and `--no-wait`.
`--dry-run` previews the resolved request. The global `--output` flag
controls how `gddy` displays results.

List plugins, preview an update, or start an update and resume it by ID.

```bash
gddy hosting plugin list --app-id MHWP-a1b2c3d4e5
gddy hosting plugin update --app-id MHWP-a1b2c3d4e5 --plugin akismet --dry-run
gddy hosting plugin update --app-id MHWP-a1b2c3d4e5 --plugin akismet --no-wait
gddy hosting plugin update --app-id MHWP-a1b2c3d4e5 --resume k3x9m2q7ab
```

Put command definitions under `rust/src/hosting/{plugin,theme,core,cache}/`
and share the execution client workflow under `rust/src/hosting/execution/`.

## Shared command behavior

1. **Validate locally.** Reuse `is_wordpress_site_id` to validate `--app-id`
   and send the canonical `MHWP-` prefix to the API. For a Node.js app ID,
   direct the user to a Managed WordPress site ID. Parse `--plugin` as one
   slug of up to 1,024 characters, starting with an ASCII letter or digit.
   Allow ASCII letters, digits, hyphens and underscores. Return
   `VALIDATION_ERROR` with a `fix` for invalid inputs or flag combinations.
2. **Prepare the request.** An explicit `--resume` goes straight to "Resume
   an accepted run". Otherwise map the command to `runner`, `action` and a
   `command` array in code. Build the array from the fixed action words and,
   for plugin changes, the validated slug. Display and wait flags affect only
   the CLI. An update of Akismet maps to `WP_CLI`, `plugin.update` and
   `["plugin", "update", "akismet"]`. Validate the actual
   serialized UTF-8 JSON body, including escaping, against the 16 KiB
   (16,384-byte) limit. A larger body returns `VALIDATION_ERROR` with a fix
   to shorten the input.
3. **Check availability or recover.** Request `hosting.execution:read`.
   A live submit checks for a recovery record matching the prepared request
   and resumes by ID if known. For a matching unresolved submit, apply the
   recovery window and reuse the original key and body. For a new submit or
   dry run, call `GET /apps/{appId}/execution-runners` to confirm `WP_CLI`
   accepts a command and advertises the action for this site. If the action
   is absent or the API says executions are disabled, report that this
   command is unavailable for the site. `--dry-run` returns the preview here.
4. **Submit.** For a live run, request `hosting.execution:execute` for the
   same customer as the read credential. Before sending
   `POST /apps/{appId}/executions`, verify the pending record or persist a
   new one with a UUID v4 key. Send `runner`, `action` and `command` with
   that `Idempotency-Key`. Save the execution ID from a usable `202` before
   polling. With `--no-wait`, show the ID and resume command and exit 0. See
   "Retries and idempotency".
5. **Wait** (the default). Flush a diagnostic to stderr with the accepted ID
   and a resume command for the same site and action. If the current response
   already has a verdict, proceed to output. Otherwise poll
   `GET /apps/{appId}/executions/{executionId}` until `status` is `COMPLETED`
   or `FAILED`.
   - **Timing.** Honor the optional `202` `Retry-After` before the first poll.
     Use bounded backoff like `shopping order get --wait` when there is no
     server delay. On `429`, honor `Retry-After` or `RateLimit-Reset`, even if
     the response has no body. On `503`, honor `Retry-After` when present.
   - **Unknown statuses** count as not finished.
   - **Stopping early.** On the wait deadline, return the ID and resume action
     with the proposed exit 13. If polling fails, return the read error with
     the accepted ID and the command to resume. On Ctrl-C, keep the engine's
     exit 130. The engine can drop the handler, so the saved ID and flushed
     diagnostic must be available before polling starts.
6. **Print output.** If `outputAvailable` is `true`, the CLI attempts to read
   both `STDOUT` and `STDERR`. If `outputAvailable` is `false` or a read returns
   `OUTPUT_NOT_AVAILABLE` or `OUTPUT_EXPIRED`, report that the output is
   unavailable. For an unexpected read failure, including a timeout or `503`,
   warn with the stream and failure reason and offer `--resume` when the read
   can be retried. Keep the verdict and its exit category. `truncated: true`
   warns that captured output is incomplete.

### Resume an accepted run

Use the original command with `--app-id` and `--resume <execution-id>`.
Read the execution for that app and verify that its runner is `WP_CLI` and
its action matches the named command. Then wait and fetch both streams as
usual. A mismatch returns a validation error. Resume uses only
`hosting.execution:read` and issues GET requests for the existing execution
and its output. Build the resume action from the named command template with
the app and execution IDs as structured parameters. When local recovery
already has the accepted ID, `--no-wait` returns that ID and its resume
command.

## Output formats and exit codes

There is no exit-code table in `gddy` today, and no command passes a remote
exit status through. Scripts need to tell these cases apart:
- whether the command failed or the CLI failed;
- whether a failure is final or the command is still running.

Human output (`--output human`) sends captured stdout and stderr to their
matching streams. CLI diagnostics go to stderr. With `--output json`, stdout
carries one complete result for a terminal execution, including on a nonzero
exit. It contains the execution, `stdout` and `stderr` strings for retrieved
streams or `null` for unavailable streams, and any warnings in the standard
`warnings` field. At the wait deadline, the JSON result contains the accepted
ID, last known status and resume action. `--output toon` renders the same
structured result in TOON.

| Case | Exit | Output |
|---|---|---|
| `COMPLETED` | 0 | result |
| `FAILED` with `COMMAND_NON_ZERO_EXIT` | proposed 10 | result; the remote code is in `exitCode` |
| `403 POLICY_REJECTED` at submit, or `FAILED` with `POLICY_REJECTED` | proposed 11 | error or result |
| `FAILED` with any other issue (`TIMEOUT`, `TRANSPORT_FAILURE`, `EXPIRED`, `INTERNAL_ERROR`, or a code the CLI doesn't know) | proposed 12 | result |
| No verdict at `--wait-timeout` | proposed 13 | result with the execution ID, last known status and resume action |
| Interrupted with Ctrl-C | 130 | accepted ID and resume command in the earlier diagnostic, when available |
| Polling fails after acceptance | 1 | read error with the accepted ID and resume command |
| Other CLI or API errors before a verdict | the usual non-zero exit (1) | error |

A terminal execution prints the normal result with its execution ID and
verdict. For example, a `COMPLETED` run whose `STDOUT` read times out exits 0
and warns about the failed read. A `FAILED` run retains its proposed exit code
of 10, 11, or 12 even if output retrieval fails.

A submit-time `403` carrying `POLICY_REJECTED` maps to 11. Other submit-time
`403` responses, including an empty response when an OAuth token lacks the
required scope, get the usual `FORBIDDEN` fix.

## Retries and idempotency

Save the pending key and first-attempt time in private local storage before
the first submit. Match it on restart by API environment, authenticated
customer, app and a keyed fingerprint of the request. Claim it atomically so
concurrent identical attempts share one key. Bind the fingerprint to the
request built from the named command and typed submit arguments. Keep the
arguments in memory and have the user supply them again on restart. Stop before
POST if the recovery store cannot be read safely or the key cannot be saved
durably. Use the save-before-send ordering from
[`hosting app create`](../../rust/src/hosting/app/create_keys.rs).

Bind the record to a stable authenticated identity. If submit supports opaque
PATs, use a local keyed fingerprint to recognize the same PAT. Recovery
records contain the fingerprint. A display name alone cannot establish
identity. If the credential changes while a matching request is still
unresolved, allow automatic replay only when the same customer can be
verified. Otherwise direct the user to the original credential or to
read-only resume if the execution ID is known.

Retry the public POST as the same authenticated customer, for the same app,
with the same `Idempotency-Key` and identical body. A successful replay while
the key is retained returns `202` with the original execution ID and its
current state, which may already be terminal. Keep the pending record while
acceptance is uncertain. When a usable `202` arrives, save the ID in the
record before reporting it. If `gddy` stops before the acceptance notice or
result is written, a matching restart uses that ID and read access to resume.
Retire the record after reporting the ID or after a definite refusal when
every prior attempt is known to have been refused.

- A timeout, dropped connection or ambiguous `500`, `502`, `503` or `504`
  can follow acceptance. Retry with the same key. Honor the rate-limit delay
  on `429` and use bounded backoff for `409 IDEMPOTENCY_IN_PROGRESS`, which can
  persist during the two-minute submit lease. When the current invocation's
  time budget runs out, show how to retry the same request after restart.
- A confirmed replay reads the accepted execution by ID, including after a
  submit policy change. An unresolved replay may still receive
  `403 POLICY_REJECTED` if the policy changed. Report that the earlier outcome
  is unknown and keep the pending key.
- `409 EXECUTION_CONCURRENCY_LIMIT` means a run is already queued or running
  on the site. Keep the same key if an earlier submit is still uncertain.
  When the CLI has the accepted ID, offer its resume command. Otherwise
  explain the uncertainty and provide the request ID when available.
  Surface `422 IDEMPOTENCY_KEY_MISMATCH` and keep the request from
  automatically falling back to a fresh key.

Allow automatic recovery when less than 24 hours have passed since the first
submit attempt and enough time remains for the request to reach the API. When
the retry window closes, keep an expired marker for the unresolved request so
the same invocation stops before POST. Direct the user to verify the original
execution before explicitly starting a new one. The server retains
a key for 24 hours from ordinary completion. Output expiry leaves that cutoff
unchanged. The late-retirement handling uses the applicable payload deadline
once that change is deployed. At the server cutoff, the same key and body can
start a new execution. See open question 5 for the recovery UX after the
retry window closes.

## Dry run

Every submit-capable command creates a remote run. Register each with a
context-aware handler and `.mutates(true).handles_dry_run(true)` so the
handler can honor `--dry-run`. The command's tier describes its effect on
the site.

- The dry run validates inputs, checks action availability and validates the
  serialized submit body in steps 1–3. It returns with read access before
  requesting execute access, saving a new key or submitting.
- The `with_dry_run()` preview shows the target application ID, labels it as
  the live site and displays the resolved command. JSON includes the runner
  and action. A preview can look like this.

  ```json
  {
    "appId": "MHWP-a1b2c3d4e5",
    "site": "live",
    "runner": "WP_CLI",
    "action": "plugin.update",
    "command": ["plugin", "update", "akismet"]
  }
  ```
- There is no confirmation prompt, the same as other mutating `gddy` commands.
  The help text carries an `AI assistants:` note: confirm with the user before
  running an action that changes a live site.

## Authentication and authorization

Two new scopes, declared in `rust/src/scopes/declarations.rs`:

| Scope | Commands | Section |
|---|---|---|
| `hosting.execution:read` | Account availability, preview, resume, polling and output. | `default` |
| `hosting.execution:execute` | Submit a new request or replay a pending submit. | `step_up` |

Set `.auth_optional()` so each handler controls when to resolve credentials.
Use `credential_with_scopes` through Hosting's `make_client` helper. Resolve
an execute credential only on the submit path, including for `plugin list`,
`theme list` and `core version`. This follows the
deferred authentication pattern in [the `api call` handler](../../rust/src/api/call.rs).

`:execute` qualifies for `step_up` under "can take a live site offline", one of
the four reasons in `declarations.rs`. For example, `plugin.deactivate` or a bad
`plugin.update` can break a site. The declaration gets that comment, and the
`step_up_only_scopes_are_exactly_the_sensitive_ones` test is updated.

Both scopes must be registered on the CLI's OAuth client in each environment
through #cli-dev before they can be granted. Help text never names scopes.
The gateway accepts PATs with the required scopes. Whether submits via `gddy`
should accept those PATs is open question 6.

## Output safety

Output can contain site data, and the API serves it with
`Cache-Control: private, no-store`. Both the named Hosting commands and
`gddy api call` must protect it.

- Use metadata-only `--debug transport` traces for execution routes on both
  paths. Keep request and response bodies out of the trace, including error
  responses. Record the HTTP status and request ID. Match the HTTP method
  and resolved API path so `gddy api call` applies the policy to operation
  IDs and literal paths alike.
- For execution errors, use a safe summary with the HTTP status, structured
  issue codes when present and the request ID. This applies to malformed
  response bodies and to non-success responses on both CLI paths.
- Large `stdout` must not spill into the engine's agent-output truncation files
  under `$TMPDIR/godaddy-cli/`. The output payload is excluded from that path.
- Escape ANSI and other control sequences when writing to a terminal. Piped
  output preserves the captured text returned by the API.

## Request ids and `Retry-After`

Both are new work in the hosting client:

- **`Retry-After` on success responses.** Read the optional `202` hint from
  the generated client's response headers. Preserve `RateLimit-Reset` for
  `429` responses that omit `Retry-After`.
- **`X-Request-Id` on errors.** The client sends a fresh `x-request-id` with each
  request, but `ClientError` doesn't keep it, and `error_request_id()` returns
  `None`. For execution calls, the id the API echoes back (falling back to the
  one sent) is stored on the error and printed with unexpected errors, so
  support can find the request.

## Feature gating

The `plugin`, `theme`, `core` and `cache` groups ship at `Experimental`
behind the `hosting-execution` feature flag. A test checks the groups are
hidden until revealed, like
`db_tunnel_is_gated_and_exposes_its_flags_when_revealed`.

The WordPress guide, `rust/src/hosting/guides/hosting-wordpress.md`, gets an
example for listing plugins, previewing an update and resuming an accepted
update. Register the named commands in discovery when the flag exposes them.

## CLI engine output

The engine's `StreamSender` emits NDJSON on stdout, and the renderer
currently routes completed results based on exit status. Use an opt-in
output path for these commands that writes captured streams in human mode and
one rendered result to stdout in JSON and TOON, independently of the selected
exit code. It also needs to flush the acceptance diagnostic to stderr before
polling. See "Output formats and exit codes".

## Open questions for the CLI team

1. **Resume.** Does `--resume <execution-id>` on the original named command
   give users a clear way to continue after `--no-wait` or an interruption?
2. **Exit codes.** Are the categories right, and are 10–13 acceptable? How
   should a command set its exit code through the engine? An alternative is to
   pass the remote exit code through as is. That reads more naturally in
   scripts, but it collides with the CLI's own `1`.
3. **Default `--wait-timeout`.** The API publishes no per-runner timeout, so the
   CLI needs its own default and maximum. Proposed: 120 seconds by default and
   600 at most. `shopping order get --wait` uses 15 and 60, but WP-CLI commands
   such as `plugin update` can take longer.
4. **Dry-run display.** Does showing the live-site target and resolved
   command give users enough context before they submit?
5. **Recovery after the replay window.** How should `gddy` help the user
   verify the original execution and explicitly start a new one when the
   pending key can no longer be used safely?
6. **PATs and step-up.** Should a named command accept a PAT carrying both
   required scopes at submit, or require OAuth step-up even when the PAT has
   `hosting.execution:execute`?
7. **Command tiers.** The proposal uses `Read` for list and version, and
   `Mutate` for plugin changes and cache flush. Should any plugin change
   use `Destructive` because it can take the site offline?

## Cross-team dependencies

- **BACK-4256, API contract.** The execution endpoints merged in spec v1.2.5.
  The CLI already vendors Hosting spec v1.3.0, which includes all five
  operations. Use the generated `hosting-client` methods, including the one
  for output.
- **BACK-4257, scopes.** Registers `hosting.execution:read` and `:execute` in
  the authorization service, the consent screen and the developer portal's PAT
  catalog. It also covers registering them on this CLI's OAuth client, through
  #cli-dev.
- **BACK-4258, backend, and BACK-4259, gateway routes.** Deploy the public
  execution endpoints and gateway routes in the order in "Production pilot".

## Testing

- **Unit tests with `httpmock`:**
  - reject invalid site IDs, plugin slugs and flag combinations;
  - all seven commands map to their expected action and argument array. Wait
    and display options leave the submit body identical;
  - when an action is unavailable, report an error on the named command
    before requesting execute access or submitting;
  - dry run succeeds with a read-only credential, without storing a key or
    submitting. Live calls request execute scope after discovery and before
    submit, and send no submit if execute authentication fails;
  - the shared body-size check accepts exactly 16 KiB and rejects a larger
    body, including the byte cost of multi-byte characters and JSON escaping;
  - submit saves the `Idempotency-Key` before POST. Retries for the same
    customer, app, environment and fingerprint reuse it. Concurrent identical
    requests share that key, and the file contains only recovery metadata;
  - storage failures, unverified credential changes on pending requests and
    matching expired records block a submit before POST;
  - `409` concurrency is not retried;
  - ambiguous `500`, connection loss, in-progress lease and policy refusal
    on an unresolved replay preserve the pending key;
  - a replayed `202` that is already terminal, and recovery just before,
    at and after the local deadline using a controlled clock;
  - wait honors `Retry-After` and handles a bodyless `429` with
    `RateLimit-Reset`, treats unknown statuses as not finished, and stops at
    `--wait-timeout`;
  - output gated on `outputAvailable`, unavailable or expired output keeps
    the verdict, and `truncated` produces a warning;
  - after `COMPLETED` or `FAILED`, a timeout or `503` fetching one stream
    preserves the verdict, exit category, and other stream. JSON includes the
    warning and `null` for the failed stream;
  - terminal escaping;
  - each exit code. Resume checks the runner and action before fetching
    output and can retrieve it when the action is unavailable for new
    requests.
- **Command-tree tests** through `hosting::test_support`, including the
  feature flag for the seven leaves and the `--resume` flag conflicts. Plugin
  changes require `--plugin` on submit and accept a resume ID by itself with
  `--app-id`.
- **Restart recovery test.** Drop the `202` after the server has accepted the
  request. Restart `gddy` with the same inputs and verify that it recovers the
  original execution ID with only one workflow started. Also interrupt after
  saving the ID but before reporting it and verify that a restart resumes by
  ID without submitting again.
- **Subprocess tests.** After a usable `202`, interrupt polling and check for
  exit 130, the accepted ID and the resume command. Exercise a polling error
  and the wait deadline separately. For submit and resume, verify that
  terminal success, terminal failure and wait expiry each write one parseable
  JSON result to stdout with the expected exit code. Run with `--output human`
  and capture the pipes to verify that stdout and stderr reach their matching
  streams. The resume path uses read scope and issues only GET requests.
- **Transport trace tests.** Use distinct markers for arguments and captured
  output. Check success, non-success and malformed response paths for the
  named commands and for `gddy api call` by operation ID and literal path.
  Traces and error diagnostics keep the available status and request ID
  and omit both markers. Valid responses still render the requested output.

## Production pilot

1. Verify the production backend baselines and required database migrations.
   Before opening the production gateway routes, deploy the shared per-app
   limiter fix, verify that the Node.js responses are deployed and require a
   passing production gateway config check. Keep the execution flag off by
   default.
2. Before enabling accounts, deploy the Hosting origin isolation change and
   verify its migration and authenticated upstream caller. Then deploy Airo Go
   with origin isolation and confirmed replay.
3. Verify that the gateway routes are live in every production region. Enable
   executions and the portal PAT scope picker for the designated pilot accounts
   and verify their effective rules. Register both scopes on the CLI OAuth
   client before the CLI smoke test.

Validate the public API at `https://api.godaddy.com` with the approved pilot
accounts and an owned site with executions disabled. Record HTTP status,
issue code when present, request ID and execution ID.

- **Replay.** List runners, submit `plugin list`, poll and fetch output. Repeat
  the identical body with the same retained key after confirmation. Expect
  `202` with the same ID and its current state, and zero additional Hosting
  submits. A changed body with the same retained key returns
  `422 IDEMPOTENCY_KEY_MISMATCH`. Test the retention boundary with a controlled
  clock.
- **Supported actions.** Verify the seven shopper actions and refusal of
  service-only actions.
- **Origin and ownership.** Verify that public lists, including later pages,
  show only public runs. Console live, console staging and service run IDs
  return `404 EXECUTION_NOT_FOUND` on detail and output. A second approved
  customer gets `404 APP_NOT_FOUND` on the first customer's site and
  `404 EXECUTION_NOT_FOUND` when using the first customer's execution ID on
  the second customer's own site.
- **Flag off.** All five operations on the owned flag-off site return
  `403 EXECUTIONS_NOT_ENABLED` with valid scopes. Verify that these requests
  leave the shared console rate-limit budget intact.
- **Scopes.** Run the public API matrix with valid personal access tokens
  (PATs) and OAuth access tokens. Submit requires `hosting.execution:execute`.
  The four GETs list runners, list executions, read details and read output.
  They all require `hosting.execution:read`. A pass means the request clears
  the scope check only.

  | Token scopes | Submit (POST) | Reads (all four GETs) |
  |---|---|---|
  | Neither | PAT `401`, OAuth `403` | PAT `401`, OAuth `403` |
  | Read only | PAT `401`, OAuth `403` | Pass |
  | Execute only | Pass | PAT `401`, OAuth `403` |
  | Both | Pass | Pass |

  Scope denials may have an empty body. Clients should not rely on
  `details[].issue`. The released named CLI commands require OAuth for live
  submits and refuse PATs locally before sending the POST.

- **Node.js.** All five public API operations return `501 NOT_APPLICABLE`
  with valid inputs and the required scope, for OAuth and PAT. Missing scopes
  follow the same denial matrix.

Use a direct API client for the API-only checks. Before either `gddy` path
is used on an enabled pilot site, verify the pilot build passes the transport
trace tests for the named commands and for `gddy api call`. Then exercise
both CLI flows on an enabled site.

1. Run `gddy hosting plugin list --app-id <id>` and verify it submits, waits
   and prints the plugin list.
2. Run the same command with `--no-wait`, then use the returned `--resume`
   command. Verify it prints output for the same ID using read access.

On the flag-off control site, verify that `hosting plugin list` returns a
clear unavailable-command error.

## Non-goals

- Interactive shells or arbitrary commands. Only the API's allowlist runs.
- Node.js apps, which have no runner.
- Running against the staging copy. The API targets only the live site.
- Cancelling a running execution. The API has no cancel.
