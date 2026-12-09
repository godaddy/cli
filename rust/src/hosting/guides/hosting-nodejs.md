---
summary: Create a Node.js app on GoDaddy hosting, upload your code, preview the app, and publish it, on a Web Hosting plan or on Airo App Builder
---

# `gddy hosting`: deploy a Node.js application

This guide covers the full lifecycle of a hosted Node.js application. You'll create an app, upload source code, test on a staging URL, and publish to production. An app on a Web Hosting plan also needs that plan attached before it can publish.

## Concepts

The following terms and concepts are relevant to deploying a Node.js application:

**App**: the hosted Node.js application. Create it first to get the `--app-id` used for later commands.

**Hosting product**: what hosts the app. A Node.js app runs either on a Web Hosting plan you own (`WEB_HOSTING`) or on your Airo App Builder plan (`AIRO`). The app's `hostingProduct` field shows which one.

**Environment**: each app has a PREVIEW (staging) and PUBLISH (production) environment. The CLI calls an environment a `variant`. Uploads land on PREVIEW. Promote an upload to PUBLISH after testing that the version in PREVIEW is ready to go live.

**Subscription**: a Web Hosting plan you pay for. A subscription can host one or more apps. Attach a Web Hosting app to one before its first publish. An app on Airo App Builder has no subscription to attach. If you don't have a plan, go to the "Buy a plan" section in this guide.

**Slot**: available space within a subscription for an attached app. Each app attached to a subscription takes up one slot, and a given subscription can have one or more slots.

## Create the app

App creation is asynchronous. The create command returns an operation ID immediately. The `--hosting-product` flag works with `--app-type NODEJS` only.

1. Create the app, either letting GoDaddy choose the hosting product for your account or choosing it yourself with `--hosting-product WEB_HOSTING` or `--hosting-product AIRO`:

   ```sh
   # GoDaddy chooses the hosting product
   gddy hosting app create --app-type NODEJS --name my-app

   # You choose the hosting product
   gddy hosting app create --app-type NODEJS --name my-app --hosting-product AIRO
   ```

2. Poll until the operation shows COMPLETED, then note the `app.id` in the response:

   ```sh
   gddy hosting operation get --operation-id <operation-id>
   ```

If create fails because Airo App Builder isn't available for your account, check that your Airo App Builder plan is active. Or run the command again with `--hosting-product WEB_HOSTING` to host the app on a Web Hosting plan.

## Check where the app runs

Both products take the same steps up to the preview. The steps after that differ, so check which one your app uses.

- Get the app and read its `hostingProduct` field:

  ```sh
  gddy hosting app get --app-id <app-id>
  ```

The field is `WEB_HOSTING` or `AIRO`. Go to the "Attach a plan" section later in this guide only if it's `WEB_HOSTING`. An app on `AIRO` has no plan to attach, so skip that section and the "Buy a plan" section.

## Prepare the source

The GoDaddy hosting platform is flexible, supporting a wide range of Node.js app frameworks. You can deploy source code as a `.zip` file of your project directory.

The top level of the project must include a `package.json` file at the top level containing:
  - A non-empty `name`
  - A `version`
  - A `main` entry point
  - A `build` script (use `echo build` if nothing needs compiling)
  - A `start` script

Any package needed during build or start must be in `dependencies`, not `devDependencies`.

The `start` script is what GoDaddy's hosting platform will invoke to run your application. When started, your application must open a listener (like a web server) to the TCP port number present in the `process.env.PORT` environment variable.

When zipping your project, exclude the `node_modules` directory.

For a full list of application requirements and instructions on preparing a `.zip` file for uploading, go to [Node.js app requirements](https://developer.godaddy.com/en/docs/api-users/hosting/app-requirements).

## Upload the source code

This deploys code to the app's PREVIEW environment. You can run these steps again to replace your earlier upload.

1. Upload the source code:

   ```sh
   gddy hosting source upload --app-id <app-id> --file ./app.zip
   ```

2. Poll the import until it shows COMPLETED:

   ```sh
   gddy hosting source status --app-id <app-id> --import-id <import-id>
   ```

## Preview the app

After the import is `COMPLETED`, the app is live on its `PREVIEW` URL.

- Get the app and read its URLs:

  ```sh
  gddy hosting app get --app-id <app-id>
  ```

The `urls` field shows the address for each environment.

## Attach a plan (Web Hosting apps, first deploy only)

An app on a Web Hosting plan must have that plan attached before its first publish. Skip this section for an app on Airo App Builder. Its `subscription get` and `subscription attach` commands fail because the app has no hosting plan. Skip this section on later deploys.

1. Check whether the app is already on a subscription:

   ```sh
   gddy hosting subscription get --app-id <app-id>
   ```

2. If the app isn't on a subscription, list the subscriptions and find one with open slots (`availableSlots > 0`):

   ```sh
   gddy hosting subscription list --hosting-product=WEB_HOSTING
   ```

3. If you found a subscription with an open slot, attach the app to it:

   ```sh
   gddy hosting subscription attach --app-id <app-id> --subscription-id <subscription-id>
   ```

If the app is already on a subscription, skip steps 2 and 3. If several plans have open slots, pick the one you want. If `totalAvailableSlots` is 0, go to the "Buy a plan" section later in this guide.

## Buy a plan

To publish an app on a Web Hosting plan to a live URL, you must attach the app to a plan you own. An app on Airo App Builder uses your Airo App Builder plan instead, so don't buy a Web Hosting plan for it. Buy a plan if none has an open slot, or if you want a separate one.

1. Find a plan in the catalog:

   ```sh
   gddy shopping catalog search --category webHosting
   ```

   AI assistants: if an existing plan has an open slot, tell the user and let them choose between attaching the app to it and buying a new plan. Buying is a purchase, so follow the consent steps in `gddy guide shopping` before checkout.

2. Check out by following `gddy guide shopping`.

3. When the order completes, poll the subscription list until a plan with a free slot displays whose `subscriptionId` wasn't in the list before checkout:

   ```sh
   gddy hosting subscription list --hosting-product=WEB_HOSTING
   ```

Attach the app to that plan, as the "Attach a plan" section earlier in this guide describes.

## Publish the app

Publishing promotes the tested upload from PREVIEW to PUBLISH, the production environment. A Web Hosting app needs a plan attached before its first publish.

1. Publish the app:

   ```sh
   gddy hosting deployment publish --app-id <app-id>
   ```

2. Poll until the deployment shows COMPLETED:

   ```sh
   gddy hosting deployment get --app-id <app-id> --deployment-id <deployment-id>
   ```

If publish returns `WH_PLAN_REQUIRED`, the Web Hosting app has no plan. Go to the "Attach a plan" section earlier in this guide.

For an app on Airo App Builder, publish can return these errors:

- `PLAN_UPGRADE_REQUIRED`: your Airo App Builder plan doesn't let the app go live. Upgrade the plan on the page that the error names, then publish again.
- `APP_SUSPENDED`: the app has a suspended status. Check the app and your plan in Airo App Builder, then publish again.
- An error that says going live from the command line isn't available for the app yet: publish the app from Airo App Builder.

## Attach a custom domain

Attach a `CUSTOM` domain after you publish the app. Read it back with all fields, because `domainType` isn't in the default output of `domain get` or `domain list`.

1. Attach the domain:

   ```sh
   gddy hosting domain attach --app-id <app-id> --hostname www.example.com
   ```

2. Read the domain back with all fields:

   ```sh
   gddy hosting domain get --app-id <app-id> --domain-id <domain-id> --fields all
   ```

Every domain on an app has a `domainType`:

- **`PREFIX`**: the hostname GoDaddy gives the app. By default it starts with the app's ID. A `PREFIX` domain replaces that first part with a name you choose, for example `helloworld.c39.airoapp.ai`. You change the prefix in the hosting UI, not with this CLI.
- **`CUSTOM`**: a hostname you own and attach to the app. If its DNS is on GoDaddy, you don't need to do anything more.

The following examples show the `data` part of the output. The CLI also prints `next_actions`, which suggests the command to detach the domain. This is a `PREFIX` domain:

```json
{
  "domainId": "aGVsbG93b3JsZC5jMzkuYWlyb2FwcC5haQ",
  "domainType": "PREFIX",
  "hostname": "helloworld.c39.airoapp.ai",
  "role": "PRIMARY",
  "verificationStatus": "ACTIVE"
}
```

This is a `CUSTOM` domain that isn't verified yet:

```json
{
  "domainId": "d3d3LmV4YW1wbGUuY29t",
  "domainType": "CUSTOM",
  "hostname": "www.example.com",
  "role": "PRIMARY",
  "verificationStatus": "PENDING"
}
```

For a CUSTOM domain whose DNS isn't on GoDaddy, poll `hosting domain get` and apply records at the external DNS host as fields become non-null:

| When | Record | Target |
|---|---|---|
| `certificateValidationCname` has a value | CNAME `_acme-challenge` | that hostname (proves ownership / issues TLS) |
| `anycastIp` has a value | A for the attached hostname | that IPv4 address (traffic to hosting) |

Keep polling until `verificationStatus` is `ACTIVE`. `cdnStatus` follows CDN provisioning (`INIT` → `PENDING` → `ACTIVE`).

## Redeploy the app

Skip the "Create the app" and "Attach a plan" sections. The app already exists, and a Web Hosting app already has its plan.

1. Upload the source again, as the "Upload the source code" section earlier in this guide describes.

2. Wait for the import to complete.

3. Publish again, as the "Publish the app" section earlier in this guide describes.

## Other commands

| Command | Purpose |
|---|---|
| `hosting app status` | Runtime status for PREVIEW and PUBLISH |
| `hosting app restart --variant <PREVIEW\|PUBLISH>` | Restart an environment |
| `hosting log list` | Fetch log entries (filter by `--variant`, `--level`, `--since`) |
| `hosting secret create/update/delete/list/sync` | Manage per-environment secrets |
| `hosting domain attach/get/detach/list` | Custom domains. Get returns DNS targets for external DNS |
| `hosting runtime get` | View the Node.js runtime version |
| `hosting source github` | Deploy code from a repo already linked in the hosting UI (`source` is GitHub on `app get`) |

## Related

- `gddy guide hosting`: the other hosting products and the commands they share.
- `gddy guide auth`: how authentication and credential storage work.
