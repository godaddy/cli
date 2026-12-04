---
summary: How authentication and authorization works with gddy
---

# GoDaddy CLI authentication

The GoDaddy CLI supports two ways to authenticate:

- **OAuth with `gddy auth login`**: interactive, browser-based login.
- **Personal Access Token (PAT) with `gddy pat add`**: non-interactive, long-lived token. Best for CI/CD, scripts, and headless environments.

You can set up both at the same time. For each environment, the CLI uses a PAT when one is available. Otherwise it falls back to OAuth. Go to the "How the CLI chooses a credential" section later in this guide for the full precedence order.

Each command that requires authentication also has a required set of permissions, called scopes.

## Authorize the CLI with OAuth

If a command requires authentication or permissions that you haven't granted yet, `gddy` opens the browser to a GoDaddy login screen. It asks you to confirm that you want to grant `gddy` permissions. If you don't have a GoDaddy account yet, you can register within the login screen.

After you log in, `gddy` stores an access token in your OS keychain (or a protected file fallback) and reuses it until it expires. If a command needs wider scopes, the CLI may re-prompt through the browser to grant those additional permissions.

To authenticate in advance, run the login command yourself. The `gddy auth login` command grants most scopes by default. Run `gddy auth scope` to view a list of all available scopes. To choose which ones to grant, go to the "Choose the scopes to grant" section later in this guide.

- Sign in:

  ```sh
  gddy auth login
  ```

Run `gddy auth status` to check your current authentication status and which scopes you've authorized.

### Choose the scopes to grant

By default, `gddy auth login` grants the scopes that most commands need. You can add to that set or replace it, without typing every scope name. The sections after this one cover the details.

Add scopes to the defaults with `--scope`:

```sh
gddy auth login --scope 'domains.domain:update'
```

Grant only the scopes you name with `--only-scopes`. This is the way to limit a login to what a task needs, for example a read-only session:

```sh
gddy auth login --only-scopes read
```

Both flags take one scope per flag, or several separated by commas or spaces, so `--only-scopes read --only-scopes write` and `--only-scopes read,write` mean the same thing. You can mix scope names with the shortcuts in the next section.

#### Use scope shortcuts

A shortcut stands for a group of scopes. Every shortcut expands to scopes that `gddy auth scope` lists, and a shortcut that matches nothing is an error, so a typo never grants less than you meant.

| Shortcut | Grants |
| --- | --- |
| `default` | The scopes granted at login when you don't choose any. |
| `all` | Every scope, including the sensitive ones that normally ask for consent only when a command needs them. |
| `read` | Every scope that only reads. Other actions work the same way, for example `write`, `create`, `update` and `execute`. |
| `shopping.*` | Every scope for one area. Use `*` to match any text, so `hosting.*:read` grants every hosting read. |

Put quotes around a shortcut that contains `*`, so your shell doesn't expand it first: `--only-scopes 'shopping.*'`.

AI assistants: plain `gddy auth login` grants the default scopes, which cover nearly every command, and a command that needs a sensitive scope asks for it when it runs. Prefer that. Don't add `--only-scopes`, `all` or a broad shortcut on your own initiative: a login narrowed with `--only-scopes` asks the user for consent again each time a command needs something more, so use it only when the user asks for a restricted session. If the user asks for `all`, or for a shortcut that includes sensitive scopes (for example `shopping.*`, `domains.*`, `hosting.*` or an action such as `execute`), tell them it can spend money, change nameservers, delete an app or open database access, and confirm before you run it. When you already know the whole task needs a particular sensitive scope, you can request just that scope with `--scope` so the user sees one consent screen instead of two: find it with `gddy auth scope --command "<command>"` and tell the user why first.

#### Limit a login to the scopes you name

With `--only-scopes`, the login asks for the scopes you name instead of the defaults. It also asks for the permissions that let `gddy` identify you and keep you signed in, since the login can't work without them. They don't give access to your data.

A login you limited stays limited for as long as `gddy` can keep you signed in. If a command later needs a scope you didn't grant, `gddy` opens the browser and asks for that scope along with the ones you already have. It doesn't add the default scopes. If the session ends and `gddy` can't renew it, for example because it expired or you signed out, the next command starts a new login. That login asks for the default scopes again. Run `gddy auth login --only-scopes` again with the scopes you chose, for example `gddy auth login --only-scopes read`, to keep it limited. Run `gddy auth login` to go back to the defaults.

## Personal Access Tokens

Personal Access Tokens, or PATs, allow you to assign permissions to the CLI in cases where an interactive browser experience isn't possible.

### Create a PAT

Create a PAT in the Developer Portal, then store it in the CLI.

1. Run `gddy pat create` to open the Personal Access Token page in your browser.
2. Select **+ Generate Token**.
3. In the **Generate personal access token** dialog, fill in a **Name**, an **Expiration** (in days), and the **Scopes** the token needs.
4. Select **Generate Token**, and copy the token that the "Copy your new token" dialog shows.

Scopes look like `domains.domain:read` or `domains.dns:update`. Go to the [PAT scopes reference](https://developer.godaddy.com/en/docs/api-users/auth#pat-scopes) for the full list. Run `gddy auth scopes --fields scope,commands` to see a list of all scopes supported by the CLI and which commands they enable.

The dialog shows the token once, so copy it immediately. You can't retrieve it again from the Personal Access Token page. If you lose it, revoke it and generate a new one.

### Store a PAT in the CLI

The CLI saves PATs to your platform's `gddy` configuration directory (for example `~/.config/gddy/pat.toml` on Linux) with owner-only permissions where the platform supports it (`0600`). Reading the token from stdin keeps it out of shell history. Alternatively, pass it explicitly with `--token`, as in `gddy pat add --env prod --token 'gd_pat_...' "CI token"`.

- Read the token from stdin and store it:

  ```sh
  echo 'gd_pat_...' | gddy pat add --env prod "CI token"
  ```

### List your PATs

The list shows only the last four characters of each PAT.

- List the stored PATs:

  ```sh
  gddy pat list
  ```

### Remove a PAT

Removing a PAT deletes it from the CLI for one environment. It doesn't revoke the token. To revoke it, go to the [Personal Access Token page](https://developer.godaddy.com/personal-access-token) in the Developer Portal.

- Remove the PAT for an environment:

  ```sh
  gddy pat remove --env prod
  ```

### Use PATs in CI

An alternative to storing a PAT is to supply it through the `GDDY_PAT` environment variable. Use `GDDY_PAT_PROD` and `GDDY_PAT_OTE` if you are working with multiple environments.

1. Export the PAT, either one token for every environment or one for each:

   ```sh
   # One token for every environment
   export GDDY_PAT=gd_pat_...

   # One token for each environment
   export GDDY_PAT_PROD=gd_pat_...
   export GDDY_PAT_OTE=gd_pat_...
   ```

2. Run the command:

   ```sh
   gddy domain list
   ```

### How the CLI chooses a credential

For each command, the CLI resolves credentials in this order:

1. `GDDY_PAT_<ENV>` environment variable
2. `GDDY_PAT` environment variable
3. Stored PAT for the environment in the `gddy` configuration directory (for example `~/.config/gddy/pat.toml` on Linux)
4. OAuth token from `gddy auth login` (browser flow)

If you have a PAT set up, the CLI sends it as:

```text
Authorization: Bearer gd_pat_...
```

The GoDaddy API gateway exchanges the PAT for a short-lived access token and enforces the PAT's scopes. If a command needs scopes the PAT doesn't grant, the API returns `403` and the CLI surfaces that error.

### Security notes

- Treat PATs like passwords. Don't commit them to source control.
- Prefer `GDDY_PAT_<ENV>` environment variables in CI over storing PATs in the registry file.
- Regenerate leaked PATs on the [Personal Access Token page](https://developer.godaddy.com/personal-access-token) immediately.
- The CLI only validates PAT format before storing, but it **doesn't** contact the API to verify the PAT is still active or has the scopes you need.
