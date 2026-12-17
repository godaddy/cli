---
summary: Create a managed WordPress site, rename or delete it, and take it live or back behind a placeholder page
---

# `gddy hosting`: managed WordPress sites

Managed WordPress sites live inside an Airo App Builder subscription. Use the CLI to create the site, find its URL, rename or delete it, and check its PHP and WordPress versions. You can also switch between the live site and a placeholder page. Use WordPress admin to edit pages, posts, plugin and theme settings, and the site title. Open WordPress admin by signing in to [Airo App Builder](https://airo-builder.godaddy.com/apps) and opening the site.

## Concepts

The following terms and concepts are relevant to managed WordPress sites:

**Site**: the WordPress app, created with `--app-type MHWP`. Unlike a Node.js app there's no source upload, no build and no deployment, and no PREVIEW environment. The site comes up ready to serve and is reachable at `urls.publish` on `app get` after creation completes. The display name you pass as `--name` labels the app in the CLI and in Airo App Builder. It doesn't become the WordPress site title.

**Placeholder page**: what the site shows instead of its content until it's taken live or after it's unpublished.

**Published-site slot**: a live site uses one slot on the plan. The free plan has no slots, so you can't take a site live on it.

**Operation**: create, publish, and unpublish return an operation ID. Run `hosting operation get` to check the status of the operation until it reaches a `COMPLETED` or `FAILED` state.

## Create the site

To create a WordPress site, start the create operation and then read the new site's ID from the result.

1. Create the site:

   ```sh
   gddy hosting app create --app-type MHWP --name my-site
   ```

2. Poll until the operation shows `COMPLETED` (usually a few seconds) or `FAILED`. If it shows `FAILED`, check `error` in the response. When it shows `COMPLETED`, take `app.id` from the response:

   ```sh
   gddy hosting operation get --operation-id <operation-id>
   ```

3. Read the site's URL:

   ```sh
   gddy hosting app get --app-id <app-id>
   ```

## Take the site live

Going live needs a plan with a free published-site slot. The command returns an operation ID to poll. `hosting deployment publish` doesn't apply to WordPress sites. If publishing fails, go to the "Fix publishing errors" section later in this guide.

1. Publish the site:

   ```sh
   gddy hosting app publish --app-id <app-id>
   ```

2. Poll until the operation shows `COMPLETED` or `FAILED`. If it shows `FAILED`, check `error` in the response:

   ```sh
   gddy hosting operation get --operation-id <operation-id>
   ```

## Take the site offline

Unpublishing shows visitors to your site a placeholder page. Your site's content remains in place for you to edit and re-publish later. The command returns an operation ID to poll if you want to wait for the unpublish to complete.

1. Unpublish the site:

   ```sh
   gddy hosting app unpublish --app-id <app-id>
   ```

2. Poll until the operation shows `COMPLETED` or `FAILED`. If it shows `FAILED`, check `error` in the response:

   ```sh
   gddy hosting operation get --operation-id <operation-id>
   ```

## Fix publishing errors

If publishing fails because no slots are available, upgrade the plan in Airo App Builder or unpublish another site first. These errors can happen:

| Error | Meaning | Next step |
|---|---|---|
| Plan has no free slot | The plan allows no more live sites | Upgrade the plan in Airo App Builder, or `hosting app unpublish` another site |
| Subscription not active | The Airo App Builder subscription is inactive. You can still take a site offline | Reactivate the subscription, then publish again |
| Change still running | A publish or unpublish for this site hasn't finished, or another change on this subscription is still in progress. Retry shortly | Check the operation status with `hosting operation get --operation-id <operation-id>`, then retry after it's completed |
| Service unavailable | The service couldn't check the plan limit | Wait a moment and run the command again |

## Rename the site

The new name labels the site in the CLI and in Airo App Builder. It isn't the WordPress site title.

- Update the site's name:

  ```sh
  gddy hosting app update --app-id <app-id> --name my-site
  ```

The command has these options:

| Option | Description |
| ------ | ----------- |
| `--app-id` | The ID of the site. |
| `--name` | The new label for the site. It isn't the WordPress site title, which you edit in WordPress admin. It must be 1 to 200 characters and can't contain `<`, `>` or control characters, including tabs and line breaks. |
| `--root-path` | Don't pass this. It doesn't apply to a WordPress site, and if you include it, nothing changes, not even the name. |

## Delete the site

Deletion removes the site and its content. It can't be undone.

1. Delete the site:

   ```sh
   gddy hosting app delete --app-id <app-id>
   ```

2. Check the status:

   ```sh
   gddy hosting app get --app-id <app-id>
   ```

The command returns after deletion has started. `hosting app get` shows status DELETING until deletion finishes, and then reports it wasn't found. There is no operation to poll. If the service is temporarily unavailable, wait a few seconds and run the command again. To take the site offline but keep its content, run `hosting app unpublish` instead.

## Read the PHP and WordPress versions

The runtime shows which WordPress and PHP versions the site runs.

- Get the runtime for the site:

  ```sh
  gddy hosting runtime get --app-id <app-id>
  ```

## What the CLI doesn't do for WordPress sites

Deployments, restarts, source imports, secrets, logs, custom domains and plan attachment aren't part of the WordPress product at all. The platform chooses the subscription for you when it creates the site. Edit pages, posts, and site settings in WordPress admin.

## Turn on experimental WordPress commands

Ask the person who invited you to the pilot to confirm access for your GoDaddy account and site. Then turn on the commands in the CLI.

1. Open or create `environments.toml` in your `gddy` configuration folder.

   The folder is usually `~/.config/gddy` on Linux, `~/Library/Application Support/gddy` on macOS, or `%APPDATA%\gddy` on Windows. If you set `XDG_CONFIG_HOME`, use its `gddy` folder.

2. Add this setting for the environment you use for the pilot.

   ```toml
   [prod.feature_overrides]
   hosting-execution = "ga"
   ```

   The example uses `prod`. Replace it with your pilot environment if it differs. If your file already has that section, add `hosting-execution` to it.

3. Check that `visible` is `true` for the commands, then open the guide for that environment.

   ```sh
   gddy flags info hosting-execution --env prod
   gddy guide hosting-wordpress --env prod
   ```

## Run commands on the live site

You can list, update, activate, and deactivate plugins, list themes, check the WordPress version, and flush the cache. These experimental commands run on the live site and wait for a result by default.

Starting a new run requires browser sign-in, even for `plugin list`. You can use a personal access token (PAT) with permission to read WordPress runs to preview a command or resume an accepted run.

An exported `GDDY_PAT` or environment-specific variable like `GDDY_PAT_PROD` takes precedence over browser sign-in. Unset both variables that apply to your environment before signing in. In Bash or Zsh, use this example for `prod`.

```sh
unset GDDY_PAT GDDY_PAT_PROD
gddy auth login --env prod
```

Find the site ID with `gddy hosting app list --app-type MHWP --env prod`. Use the same environment for the following commands as you did for sign-in.

1. List plugins on the site.

   ```sh
   gddy hosting plugin list --app-id MHWP-a1b2c3d4e5 --env prod
   ```

2. Preview the target and command for an update.

   ```sh
   gddy hosting plugin update --app-id MHWP-a1b2c3d4e5 --plugin akismet --dry-run --env prod
   ```

3. Start the update and get its run ID.

   ```sh
   gddy hosting plugin update --app-id MHWP-a1b2c3d4e5 --plugin akismet --no-wait --env prod
   ```

4. Use the original command and the returned ID to wait for the result.

   ```sh
   gddy hosting plugin update --app-id MHWP-a1b2c3d4e5 --resume <run-id> --env prod
   ```

Use `--wait-timeout 180` to poll an accepted or resumed run for up to three minutes. The run keeps going if the CLI stops waiting. Keep the run ID and use the suggested resume command.

## Recover an unconfirmed run

If the CLI couldn't confirm submission and you have no run ID, rerun the same command with the same inputs, environment, and credential while the retry window is open. If you have a run ID, use `--resume` as shown earlier in this guide.

If the retry window has closed, confirm the original run ID against your records before starting another run. Contact GoDaddy support if you can't identify it. Check its result with `--resume`, then use `--resolve-recovery` with that ID, the original command, and its original inputs. Use the original environment and sign in with the same account.

```sh
gddy hosting plugin update --app-id MHWP-a1b2c3d4e5 --plugin akismet --resolve-recovery <run-id> --env prod
```

The CLI checks that the run you identified has finished and matches the site and action. It rejects runs created before the saved submission, allowing for a small clock difference.

If GoDaddy support confirms that the earlier submission never started a run, use `--confirm-no-run` with the original command and inputs. Use the original environment and sign in with the same account.

```sh
gddy hosting plugin update --app-id MHWP-a1b2c3d4e5 --plugin akismet --confirm-no-run --env prod
```

Both options clear the block for that request. To start another run, issue the original command again.

## Related

- `gddy guide hosting`: the other hosting products and the commands they share.
- `gddy guide auth`: how authentication and credential storage work.
