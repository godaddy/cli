---
summary: Manage settings on domains you already own, including auto-renew, transfer lock, and nameservers
---

# Manage domain settings

This guide is for domains you already own. Use it to inspect a domain and change settings including auto-renewal, transfer lock, and nameservers.

To **register a new domain**, follow `gddy guide domain-purchase` instead. To manage **DNS records** (for example A, CNAME, and MX), follow `gddy guide dns`.

Most setting changes run **asynchronously**: the command returns an operation ID and a status. If the status isn't finished yet, poll with `domain operation status`, then confirm with `domain get`.

## Inspect your domains

List the domains you own, then show every detail for one of them, including auto-renew, transfer lock, nameservers, privacy, and expiry.

1. List the domains you own:

   ```
   gddy domain list
   ```

2. Show the details for one domain:

   ```
   gddy domain get example.com
   ```

Use `get` after a settings change to confirm the value you expect.

## Turn auto-renewal on or off

When auto-renew is on, the domain renews automatically before it expires using the payment method on file. Turning auto-renew off means the domain won't renew on its own. Renew it before it expires if you want to keep it. Go to `gddy guide domain-renewal` to renew a domain yourself.

- Run `auto-renew set` for a domain you own, with exactly one of `--enable` or `--disable`:

  ```
  # Turn auto-renew on
  gddy domain auto-renew set example.com --enable

  # Turn auto-renew off
  gddy domain auto-renew set example.com --disable
  ```

## Lock or unlock a domain for transfer

Transfer lock (registrar lock) blocks outbound transfers to another registrar while it's on. Unlock only when you intend to allow a transfer away from GoDaddy. Lock the domain again if you decide not to transfer it.

- Run `transfer-lock set` for a domain you own, with exactly one of `--enable` or `--disable`:

  ```
  # Lock the domain
  gddy domain transfer-lock set example.com --enable

  # Unlock the domain
  gddy domain transfer-lock set example.com --disable
  ```

AI assistants: Before using `--disable` on transfer lock, confirm the end user intends to allow outbound transfer of this domain. Unlocking removes registrar-level protection against unauthorized transfers.

## Replace the nameservers

This replaces the nameservers of your domain. You only need this command if you want to manage your DNS records in a system other than GoDaddy. For instructions on managing your DNS records through GoDaddy, run `gddy guide dns`.

- Run `nameserver set` for the domain, and pass `--nameserver` once per host:

  ```
  gddy domain nameserver set example.com \
    --nameserver ns1.example.net \
    --nameserver ns2.example.net
  ```

Confirm with `gddy domain get example.com` after the operation finishes.

## Check an async operation

Setting changes return an `operationId` and a `status`. When the status is still in progress, re-check until it finishes, then confirm the domain itself.

1. Check the operation:

   ```
   gddy domain operation status <operation-id>
   ```

2. Confirm the domain:

   ```
   gddy domain get example.com
   ```

If a change fails, the operation status (or the original command error) explains why. Fix the issue and try again if appropriate.

## Related

- `gddy guide domain-purchase`: find, quote, and register a new domain
- `gddy guide domain-renewal`: quote and pay to renew a domain before it expires
- `gddy guide dns`: list, add, set, and delete DNS records
