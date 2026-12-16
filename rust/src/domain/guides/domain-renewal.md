---
summary: Quote, review, and renew a domain you own with gddy
---

# Renew a domain with `gddy`

Use this guide to renew a domain you own before it expires. You'll learn how to quote a renewal, review the price, and pay.

Renewing is a quote-then-purchase flow. A renewal charges your account and can't be undone, so `purchase` needs the quote token you reviewed and `--confirm`.

## Concepts

The following terms and concepts are relevant to renewing a domain:

- **Renewal quote**: the price to renew one domain for a number of years, with the domain's current and new expiry dates. Quoting is free and changes nothing.
- **Quote token**: a single-use code that locks the quoted price and renewal length for about 10 minutes. `quote` saves the quote on your machine, so run `purchase` on the same machine.
- **Add-ons**: products attached to the domain, like privacy protection. They renew with the domain, and their cost is in the quoted price. To leave an add-on out, cancel it in your GoDaddy account before you quote.
- **Expiry date**: the quote shows the date the renewal should produce. The result of `purchase` shows the final date after the renewal completes.

The quoted price doesn't include taxes and fees. GoDaddy adds the ICANN fee and any applicable taxes when you renew, so the total charged is higher than the quoted price. Whether tax applies depends on the billing address of your payment method. After the renewal completes, `purchase` gives you the order ID, and `gddy shopping order get <order-id>` shows the total charged.

## Renew a domain

To renew a domain, run these commands in order. You need a payment method on file. Add one with `gddy payment-method add`.

1. (_Optional_) Check when the domain expires:

   ```
   gddy domain get example.com
   ```

2. Quote the renewal for the number of years you want. The default is 1 year. The registry limits the total registration term, counting the time the domain has left. A long period can fail for a domain that already has years remaining.

   ```
   gddy domain renewal quote example.com --period <years>
   ```

3. Read the quote, which shows the price, the current and new expiry dates, and the `quoteToken` with the time it expires (about 10 minutes).

4. Renew the domain, confirming the charge:

   ```
   gddy domain renewal purchase --quote-token <quote-token> --confirm
   ```

5. (_Optional_) Wait for the renewal to complete. The renewal runs in the background. `purchase` waits up to about a minute for it to finish, then reports the `status` (`COMPLETED` when done) and the domain's new `expiresAt`. If it gives up waiting before the status is final, it gives you an operation ID. Check progress with:

   ```
   gddy domain operation status <operation-id>
   ```

When `quote` or `purchase` can't go ahead, the error says why and what to do. The common reasons are:

- **Too early**: the domain is too far from its expiry date to renew yet. Renew closer to that date.
- **Period too long**: the period would take the domain past the registry's maximum term. Quote a shorter period.
- **Not renewable**: the domain's status doesn't allow renewal, for example because it already expired. Run `gddy domain get example.com` to check its status.
- **Quote changed**: you renewed the domain another way, or its price changed, after you quoted. Quote again.
- **Quote already used**: the renewal might have gone through. Check the expiry date with `gddy domain get example.com` before you quote again, so you don't renew twice.

## Automatically renew a domain

GoDaddy can automatically renew your domains instead so you don't have to.

- Turn on auto-renew:

  ```
  gddy domain auto-renew set example.com --enable
  ```

Go to `gddy guide domain-settings` for more details.

## Related

- `gddy guide domain-settings`: turn auto-renew on or off and change other settings on a domain you own
- `gddy guide domain-purchase`: find, quote, and register a new domain
