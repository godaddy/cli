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

To authenticate in advance, run the login command yourself. To add additional permission scopes, repeat the `--scope x` argument for each one. Most scopes are granted by default. Run `gddy auth scope` to view a list of all available scopes.

- Sign in:

  ```sh
  gddy auth login
  ```

Run `gddy auth status` to check your current authentication status and which scopes you've authorized.

## Personal Access Tokens

Personal Access Tokens, or PATs, allow you to assign permissions to the CLI in cases where an interactive browser experience isn't possible.

### Create a PAT

You create a PAT in the Developer Portal, then store it in the CLI.

1. Run `gddy pat create` to open the Personal Access Token page in your browser.
2. Select **+ Generate Token**.
3. In the **Generate personal access token** dialog, fill in a **Name**, an **Expiration** (in days), and the **Scopes** the token needs.
4. Select **Generate Token**, and copy the token that the "Copy your new token" dialog shows.

Pass `--env <env>` to `gddy pat create` for a non-prod environment. If the browser doesn't open, visit the URL the command prints. It already points at the right environment's Developer Portal, unlike the [prod-only page](https://developer.godaddy.com/personal-access-token) linked elsewhere in this guide.

Scopes look like `domains.domain:read` or `domains.dns:update`. Go to the [PAT scopes reference](https://developer.godaddy.com/en/docs/api-users/auth#pat-scopes) for the full list. A write-scoped token also satisfies reads for the same resource. The API refuses writes from a read-scoped token.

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

Instead of storing a PAT in the registry, supply it through an environment variable. Use `GDDY_PAT` for every environment, or `GDDY_PAT_PROD` and `GDDY_PAT_OTE` for one environment each. A per-environment variable takes precedence over `GDDY_PAT`. Go to the "How the CLI chooses a credential" section later in this guide for the full order.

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
   gddy domain list --env prod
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
