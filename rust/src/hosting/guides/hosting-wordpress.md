---
summary: Create a managed WordPress site, rename or delete it, and take it live or back behind a placeholder page
---

# `gddy hosting`: managed WordPress sites

Managed WordPress on this platform is a WordPress site that lives inside an Airo App Builder subscription, not a hosting plan of its own. The CLI creates the site, tells you its URL, renames or deletes it, reads its PHP and WordPress versions, and switches it between live and a placeholder page. You edit everything inside the site in WordPress itself: pages, posts, themes, plugins, and the site title. Open the WordPress admin by signing in to [Airo App Builder](https://airo-builder.godaddy.com/apps) and opening the site.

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
| Subscription not active | The Airo App Builder subscription is inactive; taking a site offline still works | Reactivate the subscription, then publish again |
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

`hosting app list`, `get`, `status`, `update`, `delete`, `publish`, `unpublish` and `hosting runtime get` are the commands that work. Deployments, restarts, source imports, secrets, logs, custom domains and plan attachment aren't part of the WordPress product at all. The platform chooses the subscription for you when it creates the site. WordPress content and settings are never managed from the CLI.

## Related

- `gddy guide hosting`: the other hosting products and the commands they share.
- `gddy guide auth`: how authentication and credential storage work.
