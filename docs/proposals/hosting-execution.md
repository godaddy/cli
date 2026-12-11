# Proposal: `gddy hosting execution` — run WP-CLI commands on Managed WordPress sites

This draft seeks CLI-team agreement on the open questions below. Implementation
starts after proposal approval. The executions contract merged in
[Hosting API spec v1.2.5](https://github.com/gdcorp-platform/hosting.application-lifecycle-specification/pull/15).

## Motivation

Customers on Managed WordPress keep running the same few WP-CLI commands, such
as listing or updating plugins. Today they need SSH and a shell on the site to
do it.

The Unified Hosting API is adding an **executions** resource for this. A client
submits an allowlisted command, polls until it finishes, and reads the captured
output. This proposal covers how `gddy` exposes it.

Commands run against the site's live (published) copy. Only allowlisted actions
run, for example `plugin.list` and `plugin.update`. The full set comes from the
API and can differ per account, so the CLI reads it from `hosting runner list`
and never hard-codes it.

## Proposed command tree

This follows the existing `hosting` layout of noun groups with verb leaves, the
same as `hosting operation get` and `hosting deployment get`.

```
gddy hosting execution run    --app-id <id> [--action <key>] [--runner <runner>] [--dry-run]
                              [--no-wait] [--wait-timeout <seconds>] -- <command>...
gddy hosting execution list   --app-id <id> [--limit <n>]
gddy hosting execution get    --app-id <id> --execution-id <id>
                              [--wait [--wait-timeout <seconds>] [--show-output]]
gddy hosting execution output --app-id <id> --execution-id <id> [--stream STDOUT|STDERR]
gddy hosting runner list      --app-id <id>
```

Examples:

```bash
gddy hosting runner list --app-id MHWP-a1b2c3d4e5
gddy hosting execution run --app-id MHWP-a1b2c3d4e5 -- plugin list --format=json
gddy hosting execution run --app-id MHWP-a1b2c3d4e5 --dry-run -- plugin update akismet
gddy hosting execution run --app-id MHWP-a1b2c3d4e5 --no-wait -- plugin update akismet
gddy hosting execution get --app-id MHWP-a1b2c3d4e5 --execution-id k3x9m2q7ab --wait --show-output
gddy hosting execution output --app-id MHWP-a1b2c3d4e5 --execution-id k3x9m2q7ab --stream STDERR
```

The `--` separator is mandatory (clap `last = true`). Everything after it is
the WP-CLI command without the leading `wp`, sent as one array element per word,
never joined into a shell string. A `--dry-run` after `--` belongs to WP-CLI,
and one before it belongs to `gddy`.

`--runner` defaults to the application's only runner when there is just one
(today, WP-CLI), so most users never type it.

Layout: `rust/src/hosting/execution/{mod,common,run,list,get,output}.rs` and
`rust/src/hosting/runner/{mod,list}.rs`, with `executions` and `runners` as
aliases, as on the other hosting groups.

## Per-command spec

### `hosting execution run`

1. **Validate locally.** Each failure is a `VALIDATION_ERROR` with a `fix`:
   - `--app-id` must be a Managed WordPress site ID with an `MHWP-` prefix
     followed by 10 lowercase letters or digits. Reuse `is_wordpress_site_id`,
     which accepts the prefix case-insensitively, and send `MHWP-` to the API.
     For a Node.js app ID, show "executions are only available for WordPress
     sites".
   - The command must have 1 to 64 words. Each word must be 1 to 1024
     characters, with no NUL, carriage return or line feed.
   - The command must not use a WP-CLI global option the API refuses at submit:
     `--path`, `--require`, `--exec`, `--ssh`, `--http`, `--config`, `--user`,
     a leading `@alias`, or a second `--`. Catching these locally gives a clear
     message instead of a remote policy refusal.
2. **Read the runners.** Request `hosting.execution:read`. For a live run
   with a matching recovery record, use its execution ID if acceptance is
   known. For an unresolved submit within the recovery window, restore the
   original runner and action and go to step 4. For a new submit or dry run,
   call `GET /apps/{appId}/execution-runners` even with `--action`. Verify that
   the runner exists and accepts `command`. `WP_CLI` requires a non-empty
   command and does not accept `inputs`.
3. **Resolve the action.** With `--action`, the key is used as given and must
   be in the runner's `actions`. Without it, the CLI joins the **first two words
   that don't start with `-`** with a dot, so `plugin list --status=active`
   becomes `plugin.list`. This is a heuristic based on how action keys are
   conventionally named; the API calls keys opaque. If there are fewer than two
   such words, or the result isn't listed, the CLI stops. The `fix` lists the
   available keys and shows the `--action <key>` form. At run time, the API
   reports a command that does not match the action as `FAILED` with
   `POLICY_REJECTED`.
4. **Prepare the request.** Validate the UTF-8 byte length of the actual JSON
   body used for submit, including JSON escaping. The maximum is 16 KiB
   (16,384 bytes). A larger body returns `VALIDATION_ERROR` with a fix to
   shorten the command. `--dry-run` returns the preview after this check.
5. **Submit.** For a live run, request `hosting.execution:execute` immediately
   before `POST /apps/{appId}/executions`. Send `runner`, `action` and `command`
   with the saved `Idempotency-Key` for a matching pending request, or save a
   new UUID v4 before the first POST. Save the execution ID from a usable
   `202` before polling. See "Retries and idempotency".
6. **Wait** (the default). Flush a diagnostic to stderr with the accepted
   execution ID and the `hosting execution get --wait --show-output` command
   for that site and ID. If the accepted response already has a verdict,
   proceed to output. Otherwise poll the execution's `links[rel=self]`
   (`GET /apps/{appId}/executions/{executionId}`) until `status` is `COMPLETED`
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
7. **Print output.** If `outputAvailable` is `true`, the CLI attempts to read
   both `STDOUT` and `STDERR`. If `outputAvailable` is `false` or a read returns
   `OUTPUT_NOT_AVAILABLE` or `OUTPUT_EXPIRED`, report that the output is
   unavailable. For an unexpected read failure, including a timeout or `503`,
   warn with the stream and failure reason. If the read can be retried, suggest
   `hosting execution output` with the same execution ID and stream. In every
   case keep the execution result and its exit category. `truncated: true`
   adds a warning that `--format=json` output may not parse. See "Output
   formats and exit codes" for stream routing.
8. **Exit.** Use the execution verdict to choose the process exit code.

`--no-wait` prints the accepted execution ID and a
`hosting execution get --wait --show-output` next action, and exits 0.

### `hosting execution list`

`GET /apps/{appId}/executions`, newest first, following `links[rel=next]` up to
`--limit`, the same as `hosting log list`. Items are deduplicated by
`executionId`, because the API warns that an execution submitted while paging
can repeat an item. The default fields are `executionId`, `action`, `status`,
`exitCode` and `createdAt`.

The list shows only executions submitted through this API for this
application. Commands the platform runs internally never appear.

### `hosting execution get`

`GET /apps/{appId}/executions/{executionId}`. `--wait` polls as `run` does.
`--show-output` requires `--wait` and fetches both streams after the execution
reaches a verdict. It uses the same output and verdict exit codes as `run`.
This resumes an accepted run with only `hosting.execution:read`. A status-only
read shows the execution details and suggests `hosting execution output` when
`outputAvailable` is `true`.

### `hosting execution output`

`GET .../output?stream=STDOUT|STDERR`, with `STDOUT` as the default. The
response's `content` string goes to the matching local stream, or into JSON
with `--output json`. `truncated` describes captured output for the whole
execution.
Two errors are reported as their own cases, not as "not found":
- `OUTPUT_NOT_AVAILABLE`: the execution hasn't finished, or never ran.
- `OUTPUT_EXPIRED`: the output was kept until `outputExpiresAt` and is gone.

A failed read by `hosting execution output` returns an error and exits 1.

### `hosting runner list`

`GET /apps/{appId}/execution-runners`. For each runner it shows `runner`,
`commandRequired`, `maxConcurrentPerApp`, and each action's `key` plus any
fields the API adds to actions later.

## Output formats and exit codes

There is no exit-code table in `gddy` today, and no command passes a remote
exit status through. Scripts need to tell these cases apart:
- whether the command failed or the CLI failed;
- whether a failure is final or the command is still running.

For `run` and `get --wait --show-output`, plain output sends captured stdout
and stderr to their matching streams. CLI diagnostics go to stderr. With
`--output json`, stdout carries one complete result for a terminal execution,
including on a nonzero exit. It contains the execution, `stdout` and `stderr`
strings for retrieved streams or `null` for unavailable streams, and any
warnings in the standard `warnings` field. Scripts can parse the result and
check the process exit code independently.

| Case | Exit | Output |
|---|---|---|
| `COMPLETED` | 0 | result |
| `FAILED` with `COMMAND_NON_ZERO_EXIT` | proposed 10 | result; the remote code is in `exitCode` |
| `403 POLICY_REJECTED` at submit, or `FAILED` with `POLICY_REJECTED` | proposed 11 | error or result |
| `FAILED` with any other issue (`TIMEOUT`, `TRANSPORT_FAILURE`, `EXPIRED`, `INTERNAL_ERROR`, or a code the CLI doesn't know) | proposed 12 | result |
| No verdict at `--wait-timeout` | proposed 13 | result with the execution ID and resume action |
| Interrupted with Ctrl-C | 130 | accepted ID and resume command in the earlier diagnostic, when available |
| Polling fails after acceptance | 1 | read error with the accepted ID and resume command |
| Any other CLI or API error before a verdict, or a failed standalone read | the usual non-zero exit (1) | error |

A terminal execution prints the normal result with its execution ID and
verdict. For example, a `COMPLETED` run whose `STDOUT` read times out exits 0
and warns about the failed read. A `FAILED` run retains its proposed exit code
of 10, 11, or 12 even if output retrieval fails.

A submit-time `403` carrying `POLICY_REJECTED` maps to 11. Other submit-time
`403` responses, including an empty response for a token without the scope,
get the usual `FORBIDDEN` fix.

## Retries and idempotency

Save the pending key and first-attempt time in private local storage before
the first submit. Match it on restart by API environment, authenticated
customer, app and a keyed fingerprint of the request. Claim it atomically so
concurrent identical attempts share one key. Keep the resolved runner and
action so a matching restart can reconstruct the same body even if runner
discovery has changed. Keep raw command arguments in memory and have the user
supply them again on restart. Use the save-before-send pattern from
[`hosting app create`](../../rust/src/hosting/app/create_keys.rs).

Retry the public POST as the same authenticated customer, for the same app,
with the same `Idempotency-Key` and identical body. A successful replay while
the key is retained returns `202` with the original execution ID and its
current state, which may already be terminal. Keep the pending record while
acceptance is uncertain. When a usable `202` arrives, save the ID in the
record before reporting it. If `gddy` stops before the acceptance notice or
result is written, a matching restart uses that ID and read access to resume.
Retire the pending record after reporting the ID.

- A timeout, dropped connection or ambiguous `500`, `502`, `503` or `504`
  can follow acceptance. Retry with the same key. Honor the rate-limit delay
  on `429` and use bounded backoff for `409 IDEMPOTENCY_IN_PROGRESS`, which can
  persist during the two-minute submit lease. When the current invocation's
  time budget runs out, show how to retry the same request after restart.
- A confirmed replay reads the accepted execution by ID, including after a
  submit policy change. An unresolved replay may still receive
  `403 POLICY_REJECTED` if the policy changed. Report that the earlier outcome
  is unknown and keep the pending key.
- `409 EXECUTION_CONCURRENCY_LIMIT` pauses recovery. Suggest checking the
  site's executions and keep the same key if the earlier submit is still
  uncertain. The list omits arguments and cannot identify the invocation on
  its own. Surface `422 IDEMPOTENCY_KEY_MISMATCH` and keep the request from
  automatically falling back to a fresh key.

Allow automatic recovery when less than 24 hours have passed since the first
submit attempt and enough time remains for the request to reach the API. When
the retry window closes, stop submitting and direct the user to verify the
original execution before explicitly starting a new one. The server retains
a key for 24 hours from ordinary completion. Output expiry leaves that cutoff
unchanged. The late-retirement handling uses the applicable payload deadline
once that change is deployed. At the server cutoff, the same key and body can
start a new execution. See open question 5 for the recovery UX after the
retry window closes.

## Dry run

`run` declares `.with_tier(Tier::Mutate).mutates(true).handles_dry_run(true)`.

- The dry run validates the inputs, reads the runners, resolves the action
  and checks the serialized submit size in steps 1–4. It returns with read
  access before requesting execute access or submitting.
- The `with_dry_run()` result shows the target application ID, labels it as
  the live site and shows the resolved runner, action and command. A preview
  can look like this.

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
| `hosting.execution:read` | `execution list/get/output`, `runner list`, and runner discovery, polling and output in `run`. | `default` |
| `hosting.execution:execute` | Submit in a live `execution run`. | `step_up` |

Set `.auth_optional()` on `run` so its handler controls when to resolve
credentials. In the handler, use `credential_with_scopes` through Hosting's
`make_client` helper. Resolve a read credential for discovery, polling and
output, and resolve an execute credential only at submit. This follows the
deferred authentication pattern in [the `api call` handler](../../rust/src/api/call.rs).

`:execute` qualifies for `step_up` under "can take a live site offline", one of
the four reasons in `declarations.rs`. For example, `plugin.deactivate` or a bad
`plugin.update` can break a site. The declaration gets that comment, and the
`step_up_only_scopes_are_exactly_the_sensitive_ones` test is updated.

Both scopes must be registered on the CLI's OAuth client in each environment
through #cli-dev before they can be granted. Help text never names scopes.
The gateway accepts PATs with the required scopes. How `gddy` should handle a
PAT for this step-up command is open question 6.

## Output safety

Output can contain site data, and the API serves it with
`Cache-Control: private, no-store`. Both the named Hosting commands and
`gddy api call` must protect it.

- Use metadata-only `--debug transport` traces for execution routes on both
  paths. Keep request and response bodies out of the trace, including error
  responses. Record the HTTP status and request ID. Match the HTTP method
  and resolved API path so `gddy api call` applies the policy to operation
  IDs and literal paths alike.
- Large `stdout` must not spill into the engine's agent-output truncation files
  under `$TMPDIR/godaddy-cli/`. The output payload is excluded from that path.
- When writing to a terminal, ANSI and other control sequences are escaped, so
  site content can't inject terminal escapes. Piped output is written
  unchanged.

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

Both groups, `execution` and `runner`, ship at `Experimental` behind the
`hosting-execution` feature flag, set on each group. A test checks the groups
are hidden until revealed, like
`db_tunnel_is_gated_and_exposes_its_flags_when_revealed`.

The WordPress guide, `rust/src/hosting/guides/hosting-wordpress.md`, gets an
executions section. It defines "runner" and "action" once, in plain words, and
the discovery metadata is updated to match.

## Things with no precedent in `gddy`

1. **Trailing `--` arguments.** No command takes them today. Global flags
   (`--output`, `--dry-run`, `--env`) must be parsed before `--`, and
   everything after it passed through untouched.
2. **Writing raw remote output to stdout and stderr.** The engine's
   `StreamSender` emits NDJSON on stdout. Use an opt-in engine output path
   for raw streams in plain mode and a single rendered result in JSON mode.
   It also needs to emit and flush the stderr diagnostic before polling.
3. **A command choosing its process exit code.** The engine currently routes
   rendered output according to the exit status. The opt-in path must let
   these commands return the selected status and write the JSON result on
   stdout independently. See "Output formats and exit codes".

## Open questions for the CLI team

1. **Shorter alias.** Should `gddy hosting exec -- <command>` (or `gddy wp`) be
   a shortcut for `hosting execution run`? This proposal leads with the noun-verb
   form used across `hosting`.
2. **Exit codes.** Are the categories right, and are 10–13 acceptable? How
   should a command set its exit code through the engine? An alternative is to
   pass the remote exit code through as is. That reads more naturally in
   scripts, but it collides with the CLI's own `1`.
3. **Default `--wait-timeout`.** The API publishes no per-runner timeout, so the
   CLI needs its own default and maximum. Proposed: 120 seconds by default and
   600 at most. `shopping order get --wait` uses 15 and 60, but WP-CLI commands
   such as `plugin update` can take longer.
4. **Dry-run display.** Does showing the live-site target, runner, action and
   command give users enough context before they submit?
5. **Recovery after the replay window.** How should `gddy` help the user
   verify the original execution and explicitly start a new one when the
   pending key can no longer be used safely?
6. **PATs and step-up.** Should `run` accept a PAT carrying both required
   scopes, or require OAuth step-up even when the PAT has
   `hosting.execution:execute`?
7. **`Tier::Mutate` or `Tier::Destructive`.** Some actions can take a site down.
   `app delete` uses `Destructive`. Should `run`?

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
  - local validation: Node.js app id, control characters, word limits, refused
    global options;
  - action inference, including global flags before the subcommand, and its
    refusal;
  - runners read even with `--action`;
  - dry run succeeds with a read-only credential, with no execute scope
    request or submit. A real run requests execute scope after discovery and
    before submit, and sends no submit if execute authentication fails;
  - dry run and submit accept a serialized body of exactly 16 KiB and reject
    a larger one. Cover multi-byte characters and JSON escaping;
  - submit saves the `Idempotency-Key` before POST. Retries for the same
    customer, app, environment and fingerprint reuse it. Concurrent identical
    requests share that key, and the file contains only recovery metadata;
  - `409` concurrency is not retried;
  - ambiguous `500`, connection loss, in-progress lease and policy refusal
    on an unresolved replay preserve the pending key;
  - a replayed `202` that is already terminal, and recovery just before,
    at and after the local deadline using a controlled clock;
  - wait honors `Retry-After` and handles a bodyless `429` with
    `RateLimit-Reset`, treats unknown statuses as not finished, and stops at
    `--wait-timeout`;
  - output gated on `outputAvailable`, unavailable or expired output keeps
    the verdict, stdout and stderr are routed, the `truncated` warning;
  - after `COMPLETED` or `FAILED`, a timeout or `503` fetching one stream
    preserves the verdict, exit category, and other stream. JSON includes the
    warning and `null` for the failed stream. A failed standalone output read
    returns exit 1;
  - terminal escaping;
  - each exit code;
  - list dedupes by `executionId`.
- **Command-tree tests** through `hosting::test_support`, including the
  feature-flag gating test and the `--show-output` requirement for `--wait`.
- **Restart recovery test.** Drop the `202` after the server has accepted the
  request. Restart `gddy` with the same inputs and verify that it recovers the
  original execution ID with only one workflow started. Also interrupt after
  saving the ID but before reporting it and verify that a restart resumes by
  ID without submitting again.
- **Subprocess tests.** After a usable `202`, interrupt polling and check for
  exit 130, the accepted ID and the resume command. Exercise a polling error
  and the wait deadline separately. For `run` and `get --wait --show-output`,
  verify a terminal success and failure each write one parseable JSON result
  to stdout with the expected exit code. In plain mode, check that captured
  stdout and stderr reach their matching streams. The resume path uses read
  scope and issues only GET requests.
- **Transport trace tests.** Use distinct markers for arguments and captured
  output. Check both success and error traces for the named commands and for
  `gddy api call` by operation ID and literal path. Each trace keeps status and
  request ID and omits both markers.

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
- **Scopes.** Run the matrix with valid OAuth tokens and again with PATs.
  A pass means the request clears the scope check. The four GETs list runners,
  list executions, read details and read output.

  | Token scopes | Submit | Four GETs |
  |---|---|---|
  | Neither | `403` | `403` |
  | Read only | `403` | Pass |
  | Execute only | Pass | `403` |
  | Both | Pass | Pass |

- **Node.js.** All five public API operations return `501 NOT_APPLICABLE`
  with valid inputs and the required scope, for OAuth and PAT. Missing scopes
  follow the same denial matrix.

The transport trace tests must pass before the CLI pilot. Use the same enabled
cohort to list runners and verify `WP_CLI` advertises `plugin.list`. Exercise
both one-command flows with `plugin list --format=json`.

1. Use `execution run` and verify it submits, waits and prints the plugin list.
2. Use `execution run --no-wait`, capture its ID and run
   `execution get --wait --show-output` for that ID. Verify it prints the same
   run's output using read access.

Try an action absent from the runner's advertised list and verify a clear
refusal.

## Non-goals

- Interactive shells or arbitrary commands. Only the API's allowlist runs.
- Node.js apps, which have no runner.
- Running against the staging copy. The API targets only the live site.
- Cancelling a running execution. The API has no cancel.
