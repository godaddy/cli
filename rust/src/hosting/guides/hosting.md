---
summary: Start here for GoDaddy hosting, including what the hosting products share and which guide covers yours
---

# `gddy hosting`: GoDaddy hosting

`gddy hosting` creates and manages hosted apps. Each hosting product has its own guide with the full walkthrough. This page covers what the products share and points you to the right guide.

## Concepts

The following terms and concepts are relevant to hosting apps with `gddy hosting`:

**App**: anything you host, whatever the product. You choose the product with `--app-type` when you create the app, and every later command takes the app's `--app-id`.

**Operation**: creating an app, and some other changes that take a while, return an operation ID straight away. Poll it with `gddy hosting operation get --operation-id <operation-id>` until its status reads COMPLETED or FAILED.

**Plan**: the subscription tier which affects the app's features and billing. How you get one, and when an app needs it, differs by product. A Node.js app runs on either a Web Hosting plan or your Airo App Builder plan, and only the Web Hosting one needs a plan attached. The product's guide explains it.

## Pick your product

| Product | `--app-type` | Guide |
|---|---|---|
| Node.js app: upload your source, preview it, then publish | `NODEJS` | `gddy guide hosting-nodejs` |
| Managed WordPress site: edit it in WordPress, no build or deploy | `MHWP` | `gddy guide hosting-wordpress` |

## Virtual private servers

A virtual private server is a separate resource from an app. It has no `--app-type`, and `hosting app list` doesn't list it. Start with `hosting vps list`, and go to `gddy guide hosting-vps` for the full walkthrough.

## Web Hosting accounts

A Web Hosting account is one Web Hosting plan with its primary domain. It's a separate resource from an app. It isn't your GoDaddy account, and it isn't a virtual private server. To see an account's status, region and IP address, run `hosting account get --account-id <account-id>`. The account ID is the ID in the address of the account's page in your GoDaddy hosting dashboard.

## Commands for any product

| Command | Purpose |
|---|---|
| `hosting app list --app-type <type>` | List your apps of one product |
| `hosting app get --app-id <app-id>` | An app's details, including its URLs |
| `hosting app status --app-id <app-id>` | Runtime status of an app |
| `hosting app publish --app-id <app-id>` | Take an app live: deploy a Node.js app's latest source, or switch a WordPress site on |
| `hosting operation get --operation-id <operation-id>` | Poll a change that takes a while |

## Related

- `gddy guide auth`: how authentication and credential storage work.
