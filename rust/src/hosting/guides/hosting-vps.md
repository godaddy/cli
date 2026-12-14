---
summary: List your virtual private servers with their status, see one in detail, and start, stop or restart it
---

# `gddy hosting`: virtual private servers

A virtual private server (VPS) is a server you rent and control. Unlike a hosted app, it isn't created with `--app-type` and `hosting app list` doesn't show it. The `hosting vps` commands work on servers you already own.

## Concepts

The following terms and concepts are relevant to working with servers:

**Server ID**: the identifier of one server, shown as `id` by `hosting vps list`. It has the form `VPS-<datacenter>-<uuid>`, for example `VPS-phx3-3f2a9c4e-1111-4a5b-8c6d-000000000001`. Copy it exactly as shown. Every server command takes it as `--server-id`, and the CLI rejects a value in any other form before it sends anything. The CLI doesn't remember a server for you.

**Data center**: where the server runs: `phx3`, `ams3` or `sin2`. One list shows servers from every data center, and the server ID already carries it.

**Operation**: a start, stop, or restart runs in the background. The command waits and prints the final state. Add `--no-wait` to return at once with an operation ID.

## List your servers

```sh
gddy hosting vps list
```

`list` returns every provisioned server with its `id`, `name` and `os`. The table shows these as ID, NAME, and OS. JSON output uses the lower-case field names. Add `--limit <n>` to cap how many come back, and `--output json` for the same fields as JSON.

The list doesn't show a server's status, plan, or IP address. Use `get` for those.

## Show one server

```sh
gddy hosting vps get --server-id VPS-phx3-3f2a9c4e-1111-4a5b-8c6d-000000000001
```

`get` shows the ID, name, status, plan, image name, and primary IP address. `status` is the platform's own value, for example `ACTIVE` (running) or `STOPPED`.

The next actions depend on the state. An `ACTIVE` server suggests `stop` and `restart`, a `STOPPED` server suggests `start`, and any other state suggests none. The suggested `stop` and `restart` commands don't include `--confirm`. Add it when you run the command.

AI assistants: `stop` and `restart` take the server offline. Before you add `--confirm`, tell the user which server will go offline and get their explicit yes. Do not infer it from a request to look at a server or to fix a problem.

## Start, stop or restart

```sh
gddy hosting vps start   --server-id <server-id>
gddy hosting vps stop    --server-id <server-id> --confirm
gddy hosting vps restart --server-id <server-id> --confirm
```

Stopping takes the server, and everything running on it, offline until you start it again. Restarting takes it offline for a short time. Both `stop` and `restart` require a `--confirm` option, and without it the command sends nothing. `start` needs no confirmation.

`start`, `stop` and `restart` check the operation every 5 seconds and gives up after 15 minutes. If the operation fails, it prints the reason and exits with an error. To check an operation later, run:

```sh
gddy hosting vps operation get --server-id <server-id> --operation-id <operation-id>
```

The operation ID is the number that `start`, `stop` and `restart` return. Note it when you use `--no-wait`, because there's no command yet to list a server's operations.

## Related

- `gddy guide hosting`: what the hosting products share.
- `gddy guide auth`: how authentication and credential storage work.
