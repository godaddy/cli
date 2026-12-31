---
summary: What to change in your scripts and settings when you upgrade gddy across a breaking release
---

# Upgrade `gddy` across a breaking release

`gddy` follows semantic versioning. A release can break your scripts only when it changes the first version number that isn't zero. While `gddy` is at version 0, that's the second number (0.2 to 0.3). From version 1 on, it's the first number (1.4 to 2.0). Patch releases never break anything (0.2.38 to 0.2.39, for example).

Run `gddy --version` to see which version you have. After `gddy update apply` crosses one of these releases, it suggests this guide.

Each section covers one step and takes its name from the two versions it connects. If you skip several releases, read every section between your old version and your new one, from the top down. Each section lists what changed, who it affects, and what to change.

## 0.1 to 0.2

This release changes how you search the command list and how you point `gddy` at a different environment. Scripts that never used `--search` or an environment override aren't affected.

### Search is a command

`--search` used to be a flag that attached to any command, and it could swallow that command's output. It's now a command of its own:

```
gddy search nameserver --scope domain
```

`--scope` limits the search to one part of the command tree, for example `domain` or `domain:list`. Passing `--search` to another command now fails with `unexpected argument '--search' found`. Replace it with `gddy search`.

### Environment variables

Overrides for an environment's endpoints now use one fixed set of names that apply to the environment you're using, whatever its name. Before, the names started with the environment's name in upper case, with hyphens replaced by underscores (`OTE_ACCOUNT_URL`).

| Before | After |
|---|---|
| `<ENV>_OAUTH_AUTH_URL` | `GDDY_AUTH_URL` |
| `<ENV>_OAUTH_TOKEN_URL` | `GDDY_TOKEN_URL` |
| `<ENV>_DOMAINS_API_URL` | `GDDY_DOMAINS_API_URL` |
| `<ENV>_ACCOUNT_URL` | `GDDY_ACCOUNT_URL` |
| `<ENV>_API_URL` | Removed. Set `api_url` in `environments.toml`. |

The CLI ignores the old names. A script that still sets them keeps running, but against the default endpoints.

### Custom environments

An environment that existed only because you set `<ENV>_API_URL` no longer resolves. `--env staging` now fails with `unknown environment "staging"` and lists the environments it knows.

Define the environment in `gddy/environments.toml` in your operating system's config directory (`~/.config/gddy/environments.toml` on Linux) instead:

```toml
[staging]
api_url = "https://api.staging.example.com"
client_id = "your-oauth-client-id"
```

Then run `gddy env set staging`, or pass `--env staging` to a single command.

### Mistakes are errors now

Settings that the CLI used to ignore without a message now stop the command:

- A malformed override, from an environment variable or `environments.toml`, fails with an error, for example `field auth_url: "not-a-url" is not a valid http(s) URL`. It used to fall back to the default endpoint. A blank override still falls back to the default.
- An unknown name for `--env` fails with an error that lists the known environments. Commands that look up an environment's API address (`gddy api` and `gddy hosting`, for example) used to use the production address without telling you.

If a script began failing after this upgrade, run it with `--debug` and check which environment variable or `--env` value it sets.

## 0.2 to 0.3

This release changes the JSON that `gddy dns add`, `gddy dns set` and `gddy dns delete` print, and what `gddy dns add --dry-run` does. Scripts that only check the exit code, or that read `domain`, `type`, `name`, `created`, `replaced`, `unchanged`, `deleted` or `failed`, aren't affected. Scripts that read a list of records out of the output of these three commands are.

### One `records` list

`add`, `set` and `delete` now return the same `records` list in a dry run and in a real run. Each entry describes one record the command changed, or with `--dry-run` would change. It has an `action`, the record's `recordId`, and the record before (`old`) and after (`new`). `gddy guide dns` describes every field.

| Command | Before | After |
|---|---|---|
| `add` | `results` held `{ "data", "status": "created" }` for each value. It showed only with `--fields results`. | `records` has one entry per created record. Read `new.data` for the value and `recordId` for the new id. `action` and `records` are in the default output. |
| `set` | `records` listed every record at the name after the change, in the form `dns list` prints. Releases before 0.2.38 returned only the counts. | `records` lists what the command did to each record, including the ones it left alone and the ones it deleted (their `new` is `null`). Read `new.data`, `new.ttl` and `recordId`. For every record now at the name, run `gddy dns list`. |
| `set --dry-run` | `plan` held `{ "action", "recordId", "data" }`, with the new value in `data` and no old value. | `records` replaces `plan`. Read the new value from `new.data` and the value it replaces from `old.data`. |
| `delete` | Listed no records. | `records` lists each removed record, with its `recordId` and its value in `old.data`. |
| `delete --dry-run` | `records` held `{ "recordId", "data", "status" }`. `status` was `would delete` or `would fail (missing recordId)`. | `action` replaces `status` and is `delete` or `fail`. Read the value from `old.data`, and the reason for a `fail` from `error`. |

The type-specific fields of a record (`priority`, `port`, `service`, `protocol`, `weight`, `flag`, `tag` and `parameters`) used to sit beside `data` in a delete preview. Now they're inside `old` and `new`.

Scripts that read the old paths get nothing back, with no error. Change them before you upgrade:

| Before | After |
|---|---|
| `.data.results[].data` | `.data.records[].new.data` |
| `.data.plan[] \| select(.action == "replace") \| .data` | `.data.records[] \| select(.action == "replace") \| .new.data` |
| `.data.records[] \| select(.status == "would delete") \| .recordId` | `.data.records[] \| select(.action == "delete") \| .recordId` |

### When nothing changes

A `set` that changes nothing used to report the action `set`, and a `delete` that matched nothing reported `delete`. They now say `nothing to change` and `nothing to delete` in both a dry run and a real run. A script that tests `action` for those runs needs the new values. The counts are a steadier test: `replaced`, `created` and `deleted` are all `0` when a `set` changes nothing.

### `add --dry-run` checks your command

`gddy dns add --dry-run` used to print `{ "command": "dns:add", "action": "dry-run: would execute" }` without reading anything. It passed input that the real command rejects. It now runs the same checks as a real `add` and reads the zone. You must log in, and it fails for the same reasons. It returns the same `records` list as a real `add`, with `action` set to `would add`. Each `recordId` is `null`, because the API assigns the id when it writes the record.

The API refuses some values because of what's already in the zone, for example a duplicate or a CNAME conflict. The preview lists each one in `records` with `action` set to `fail` and an `error` that says why. Only a preview has `fail` entries. A real run that fails stops with an error, as before. A preview can't check rules the API applies for a value, so it doesn't promise that a real run succeeds.

## 0.3 to 0.4

This release changes two things about `gddy api call`: the HTTP method it sends when you call an operation by its ID, and the request arguments it prints in verbose JSON output.

### An operation ID sets the method

An operation ID now brings its own HTTP method. `--method` used to default to `GET` for every call, so `gddy api call <operation-id>` sent a `GET` to the operation's path even when the operation is a `PUT`, `POST` or `DELETE`. It now sends the operation's own method. This affects scripts that call an operation by ID without `--method`, or with a `--method` that differs from the operation's. Calls by request path don't change.

| Command | Before | After |
|---|---|---|
| `api call updateNameservers --param ...` | Sent a `GET` to the operation's path, which usually failed with `405 Method Not Allowed`. | Sends a `PUT`, so the call changes data. |
| `api call updateNameservers --param ... --dry-run` | Sent the `GET` and printed its result. | Prints a preview and sends nothing. |

A script that left `--method` off and got a read-only result from an operation that isn't a `GET` now changes data. Before you upgrade, find calls by ID in your scripts that don't pass `--method`. To keep reading, call the request path instead, which still defaults to `GET`. Run `gddy api operation get <operation-id>` to see the operation's path.

### A different `--method` is an error

Passing `--method` with an operation ID used to send that method to the operation's path. That's how a script could call a `POST` operation's path with `--method GET`. It now fails with a validation error and sends nothing:

```
updateNameservers uses PUT, not GET
```

Drop `--method` to send the operation's own method. To send a different method to the same path, call the path:

```
gddy api call <path> --method GET
```

A `--method` that matches the operation, in any letter case, still works. So does `HEAD` for a `GET` operation.

### A malformed `--method` is a usage error

A `--method` value that isn't an HTTP method, for example one with a trailing space, now fails while `gddy` reads its arguments. It prints a plain-text usage message and exits with code 2. Before, it printed a JSON `VALIDATION_ERROR` and exited with code 3, even with `--output json`. A script that tests for that error code needs to test the exit code instead.

### The suggested next step

The first suggested next step in the output of `gddy api operation get` now calls the operation by its ID: `gddy api call <endpoint>`, with `endpoint` set to the operation ID. It used to suggest the request path followed by `--method`. A few operation IDs belong to two APIs, so `gddy api call` can't tell them apart. Those still suggest the path with `--method`. A script that reads `next_actions[0].command` needs to expect either form.

### Read request arguments from your script

Previously, `--verbose all --output json` included `metadata.args` and `metadata.effective_args`. The CLI now omits both fields for literal paths and requests that use `--body`, `--file`, `--field`, `--param`, or `--header`. It also omits them when the operation or HTTP method fails validation. The same rule applies when you request either field by name with `--verbose`.

Update scripts to use the inputs they pass to `gddy api call` in place of those metadata fields.

## 0.4 to 0.5

This release changes how `gddy shopping checkout complete` places an order. Scripts that never run that command aren't affected.

### An order needs a confirmation code

`checkout complete` now needs a confirmation code in `--confirm`, along with `--agree`. Without it, the command fails with a validation error and doesn't place the order.

| Command | Before | After |
|---|---|---|
| `shopping checkout complete <checkout-id> --agree` | Placed the order. | Fails and asks for `--confirm`. |
| `shopping checkout complete <checkout-id> --agree --confirm <code>` | Not available. | Places the order when the code matches. |
| `shopping checkout complete <checkout-id> --agree` on a session that isn't ready | Sent the request and reported what came back. | Fails before placing anything, with or without `--confirm`. |

A checkout session that's ready to place shows its confirmation code when you review it. Run `gddy shopping checkout get <checkout-id>` and read the code, or read `confirmation_code` in the `--output json` result. `checkout update` shows the code for the updated session, and `checkout create` shows it when the new session is ready to place. The code covers the items, every total, the required agreements, the legal links shown for review, and the selected payment method.

The order isn't placed if any of that changes after the review, for example when a price changes, or when you update the session. The command then fails with a validation error that shows the current total and agreements. Review the session again, and use the new code.

```
gddy shopping checkout get <checkout-id>
gddy shopping checkout complete <checkout-id> --agree --confirm <code>
```

Update any script that places orders to read the code from the review step and pass it along. Don't store a code and reuse it later. A script that reviews and places the order in one run isn't a review by a person, so make sure someone approves the total and agreements first. `--confirm` takes a code of 16 lowercase hexadecimal digits (`0` to `9` and `a` to `f`). It ignores spaces around the code, and any other value is a usage error.

### A session that isn't ready fails

`checkout complete` now fails before it places anything when the checkout session isn't ready, for example when it's already placed or in progress, or when you haven't selected a payment method. Before, it sent the request and reported whatever came back. If the session is already placed or in progress, don't place the order again. Check it with `gddy shopping checkout get <checkout-id>`.

To make a session ready, choose its payment method with `gddy shopping checkout update <checkout-id> --payment-instrument <payment-instrument-id>`, then review it again. `--payment-instrument` on `checkout complete` now only works when the session has no payment method selected, because the confirmation code covers the selected method. Passing a different method than the selected one fails with a validation error and places nothing, so select the method with `checkout update` and review the session again.
