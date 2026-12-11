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
gddy hosting execution get    --app-id <id> --execution-id <id> [--wait [--wait-timeout <seconds>]]
gddy hosting execution output --app-id <id> --execution-id <id> [--stream STDOUT|STDERR]
gddy hosting runner list      --app-id <id>
```

Examples:

```bash
gddy hosting runner list --app-id MHWP-a1b2c3d4e5
gddy hosting execution run --app-id MHWP-a1b2c3d4e5 -- plugin list --format=json
gddy hosting execution run --app-id MHWP-a1b2c3d4e5 --dry-run -- plugin update akismet
gddy hosting execution run --app-id MHWP-a1b2c3d4e5 --no-wait -- plugin update akismet
gddy hosting execution get --app-id MHWP-a1b2c3d4e5 --execution-id k3x9m2q7ab --wait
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
2. **Read the runners.** Request `hosting.execution:read` and call
   `GET /apps/{appId}/execution-runners` even with `--action`. Verify that the
   runner exists and accepts `command`. `WP_CLI` requires a non-empty command
   and does not accept `inputs`.
3. **Resolve the action.** With `--action`, the key is used as given and must
   be in the runner's `actions`. Without it, the CLI joins the **first two words
   that don't start with `-`** with a dot, so `plugin list --status=active`
   becomes `plugin.list`. This is a heuristic based on how action keys are
   conventionally named; the API calls keys opaque. If there are fewer than two
   such words, or the result isn't listed, the CLI stops. The `fix` lists the
   available keys and shows the `--action <key>` form. At run time, the API
   reports a command that does not match the action as `FAILED` with
   `POLICY_REJECTED`.
4. **Dry run.** `--dry-run` stops here and submits nothing. See "Dry run".
5. **Submit.** For a live run, request `hosting.execution:execute` immediately
   before `POST /apps/{appId}/executions`. Send `runner`, `action` and `command`
   with an `Idempotency-Key` (UUID v4) made once per invocation. See "Retries
   and idempotency".
6. **Wait** (the default). Check the `202` body first because a replay can be
   terminal. Otherwise poll the execution's `links[rel=self]`
   (`GET /apps/{appId}/executions/{executionId}`) until `status` is `COMPLETED`
   or `FAILED`.
   - **Timing.** Honor the optional `202` `Retry-After` before the first poll.
     Use bounded backoff like `shopping order get --wait` when there is no
     server delay. On `429`, honor `Retry-After` or `RateLimit-Reset`, even if
     the response has no body. On `503`, honor `Retry-After` when present.
   - **Unknown statuses** count as not finished.
   - **Stopping early.** Polling stops at `--wait-timeout`, or on Ctrl-C. Either
     way, the CLI prints the execution id with `hosting execution get --wait` as
     the next action, and exits with the "still running" code. The execution
     keeps going on the server.
7. **Print output.** If `outputAvailable` is `true`, the CLI attempts to read
   both `STDOUT` and `STDERR` and writes each retrieved stream to the matching
   local stream. If `outputAvailable` is `false` or a read returns
   `OUTPUT_NOT_AVAILABLE` or `OUTPUT_EXPIRED`, report that the output is
   unavailable. For an unexpected read failure, including a timeout or `503`,
   warn with the stream and failure reason. If the read can be retried, suggest
   `hosting execution output` with the same execution ID and stream. In every
   case keep the execution result and its exit category. `truncated: true`
   adds a warning that `--format=json` output may not parse. With
   `--output json`, return the execution, `stdout` and `stderr` as strings for
   streams read successfully or `null` for unavailable streams, and any
   warnings in the standard `warnings` field.
8. **Exit.** See "Exit codes".

`--no-wait` stops after step 5. It prints the execution id and a
`hosting execution get --wait` next action, and exits 0.

### `hosting execution list`

`GET /apps/{appId}/executions`, newest first, following `links[rel=next]` up to
`--limit`, the same as `hosting log list`. Items are deduplicated by
`executionId`, because the API warns that an execution submitted while paging
can repeat an item. The default fields are `executionId`, `action`, `status`,
`exitCode` and `createdAt`.

The list shows only executions submitted through this API for this
application. Commands the platform runs internally never appear.

### `hosting execution get`

`GET /apps/{appId}/executions/{executionId}`. `--wait` polls as `run` does,
which resumes a timed-out or interrupted `run`. The next action is
`hosting execution output` only when `outputAvailable` is `true`.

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

## Exit codes

There is no exit-code table in `gddy` today, and no command passes a remote
exit status through. Scripts need to tell these cases apart:
- whether the command failed or the CLI failed;
- whether a failure is final or the command is still running.

The second matters most. A script that retries "still running" can run
`plugin.update` twice.

| Case | Exit | Output |
|---|---|---|
| `COMPLETED` | 0 | result |
| `FAILED` with `COMMAND_NON_ZERO_EXIT` | proposed 10 | result; the remote code is in `exitCode` |
| `403 POLICY_REJECTED` at submit, or `FAILED` with `POLICY_REJECTED` | proposed 11 | error or result |
| `FAILED` with any other issue (`TIMEOUT`, `TRANSPORT_FAILURE`, `EXPIRED`, `INTERNAL_ERROR`, or a code the CLI doesn't know) | proposed 12 | result |
| No verdict yet (`--wait-timeout` reached, or interrupted) | proposed 13 | result with the execution id |
| Any other CLI or API error before a verdict, or a failed standalone read | the usual non-zero exit (1) | error |

A terminal execution prints the normal result with its execution ID and
verdict. For example, a `COMPLETED` run whose `STDOUT` read times out exits 0
and warns about the failed read. A `FAILED` run retains its proposed exit code
of 10, 11, or 12 even if output retrieval fails.

A submit-time `403` carrying `POLICY_REJECTED` maps to 11. Other submit-time
`403` responses, including an empty response for a token without the scope,
get the usual `FORBIDDEN` fix.

## Retries and idempotency

The CLI makes one `Idempotency-Key` per invocation and sends it with the same
body on every submit retry. While the key is retained, the API answers a replay
with `202` and the current state of the same execution. The contract specifies
24 hours of retention after the operation completes.

- **Retried with the same key:** request timeouts, dropped connections, `502`,
  `503` and `504`, which may all mean the API accepted the request. Also `429`,
  using the same rate-limit delays as polling. `409 IDEMPOTENCY_IN_PROGRESS`
  is retried after a short delay. Retries stop after 3 attempts or when
  `--wait-timeout` runs out.
- **Not retried:** `409 EXECUTION_CONCURRENCY_LIMIT` (another execution is
  running on the site). The CLI says so and suggests `hosting execution list`.
  On a *retry* this may be our own lost submit. The API doesn't say whether the
  idempotency check runs before the concurrency check, so the message points to
  the list in both cases.
- **`422 IDEMPOTENCY_KEY_MISMATCH`** can't happen in normal use, because the key
  never leaves the invocation. It is reported as an unexpected error.
- **After a crash or Ctrl-C during submit,** the key is lost. A rerun is a new
  execution. The network-error `fix` says to check `hosting execution list`
  before running again. Persisting the key, as `hosting app create` does in
  `create_keys.rs`, is open question 5.

None of this exists in the hosting client yet. It has no generic retry, and
`hosting app create` maps `429` to a "wait and rerun" fix. This is new
behaviour for these commands only.

## Dry run

`run` declares `.with_tier(Tier::Mutate).mutates(true).handles_dry_run(true)`.

- The dry run validates the inputs, reads the runners and resolves the action
  in steps 1–3. It returns with read access before requesting execute access
  or submitting.
- It returns the same fields as a real submit request, marked through
  `with_dry_run()`. For example:
  `{"runner": "WP_CLI", "action": "plugin.update", "command": ["plugin", "update", "akismet"], "changesSite": true}`.
- `changesSite` is a CLI-side hint. Actions whose key ends in `.list` count as
  read-only, and everything else counts as changing the site. The API doesn't
  report it. Open question 4.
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
`Cache-Control: private, no-store`. The CLI treats it the same way:

- Keep the generated Hosting client's metadata-only response traces for output.
  Redact submit bodies from `--debug transport` as well, since the `command`
  arguments may contain site data.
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
2. **Writing raw remote output to stdout and stderr.** `println!` is denied.
   Output would go through the engine's stream events, as `db tunnel` does, or
   through a new engine helper.
3. **A command choosing its process exit code.** See "Exit codes".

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
4. **`changesSite` in the dry run.** Is a CLI-side hint acceptable, or should
   the dry run only say "would run"?
5. **Persisting the idempotency key.** Should `run` keep its key on disk until
   it gets a response, as `hosting app create` does, so a rerun after a crash
   reuses it?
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
- **BACK-4258, backend.** The public `/v1/hosting` execution routes for
  Managed WordPress.
- **BACK-4259, gateway routes.** The production gateway must route the
  execution paths to the backend before the pilot.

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
  - submit sends a fixed `Idempotency-Key`, and every retry case reuses it;
  - `409` concurrency is not retried;
  - a replayed `202` that is already terminal;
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
  feature-flag gating test.
- **End to end in the production pilot.** Once the backend and production
  gateway routes are live, use the designated pilot accounts with executions
  enabled and test against `https://api.godaddy.com`.
  1. List runners for a pilot WordPress site and verify that `WP_CLI`
     advertises `plugin.list`.
  2. Submit `plugin list --format=json` with `execution run --no-wait` and
     capture the execution ID.
  3. Poll that ID with `execution get --wait` and verify `COMPLETED`.
  4. Fetch `STDOUT` with `execution output` and verify the printed plugin list.
  5. Try an action absent from the runner's advertised list and verify a clear
     refusal.

## Non-goals

- Interactive shells or arbitrary commands. Only the API's allowlist runs.
- Node.js apps, which have no runner.
- Running against the staging copy. The API targets only the live site.
- Cancelling a running execution. The API has no cancel.
