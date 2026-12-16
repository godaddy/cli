---
summary: Quote, review, and renew a domain you own with gddy
---

# Renew a domain with `gddy`

Use this guide to renew a domain you own before it expires. You'll learn how to quote a renewal, review the price, and pay.

Renewing is a quote-then-purchase flow. A renewal charges your account and can't be undone, so `purchase` needs the quote token you reviewed and `--confirm`.

## Concepts

The following terms and concepts are relevant to renewing a domain:

- **Renewal quote**: the price to renew one domain for a number of years, with the domain's current and new expiry dates. Quoting is free and changes nothing.
- **Quote token**: a single-use code that locks the quoted price and renewal length for about 10 minutes.
- **Add-ons**: products attached to the domain, like privacy protection. They renew with the domain, and their cost is in the quoted price.
- **Expiry date**: the date the domain stops working unless you renew it. The quote shows the date the renewal should produce, and the result of `purchase` shows the final date after the renewal completes.

## Renew a domain

To renew a domain, run these commands in order. The first is optional. You need a payment method on file. Add one with `gddy payment-method add`. Run `quote` and `purchase` on the same machine within the quote's 10 minutes, because `quote` saves the quote on your machine. The quoted price doesn't include taxes and fees, so the total charged is higher.

1. (_Optional_) Check when the domain expires:

   ```
   gddy domain get example.com
   ```

2. Quote the renewal for the number of years you want:

   ```
   gddy domain renewal quote example.com --period 2
   ```

3. Read the quote, which shows the price, the current and new expiry dates, and the `quoteToken` with the time it expires.

4. Renew the domain, confirming the charge:

   ```
   gddy domain renewal purchase --quote-token <quote-token> --confirm
   ```

AI assistants: Before using `--confirm`, show the end user the quoted price from `domain renewal quote` and the renewal length, and say the domain's new expiry date. Tell them the price includes any add-ons that renew with the domain, like privacy protection, and that taxes and fees such as the ICANN fee are added on top, so the total charged will be higher. Tell them the renewal can't be undone, and obtain their explicit confirmation to proceed. Do not infer confirmation from a general request to renew a domain.

The `<quote-token>` placeholder is the `quoteToken` from the quote. The sections that follow have the details for each step, in the same order.

### Choose the renewal length

Pass `--period <years>` to `quote`, from 1 to 10 years. The default is 1 year. The registry limits the total registration term, counting the time the domain has left. A long period can fail for a domain that already has years remaining. The quote token locks the period, so choose it when you quote.

### Review what you pay

The quoted price covers the domain and any add-ons that renew with it, like privacy protection. You can't leave an add-on out of a renewal. To leave one out, cancel it in your GoDaddy account before you quote.

GoDaddy adds the ICANN fee and any applicable taxes when you renew, so the total charged is higher than the quoted price. Whether tax applies depends on the billing address of your payment method. After the renewal completes, `purchase` gives you the order ID, and `gddy shopping order get <order-id>` shows the total charged.

### Wait for the renewal

The renewal runs in the background. `purchase` submits it and waits up to about a minute for it to finish, then reports the `status` (`COMPLETED` when done) and the domain's new `expiresAt`. If it gives up waiting before the status is final, it gives you an operation ID. Check progress with `gddy domain operation status <operation-id>`, then confirm the new expiry date with `gddy domain get example.com`.

### Use the quote in time

A quote expires after about 10 minutes, and each quote token works once. If `purchase` stops before it charges you, for example because you left out `--confirm`, the quote stays usable until it expires. Run `gddy domain renewal quote` again to get a new quote.

If something interrupts `purchase` after it submits the renewal, run the same `purchase` command again within the quote's 10 minutes. It picks up the renewal you already submitted and doesn't charge you twice. Don't get a new quote until you've checked the expiry date with `gddy domain get example.com`.

### Fix a rejected renewal

When `quote` or `purchase` can't go ahead, the error says why and what to do. The common reasons are:

- **Too early**: the domain is too far from its expiry date to renew yet. Renew closer to that date.
- **Period too long**: the period would take the domain past the registry's maximum term. Quote a shorter period.
- **Not renewable**: the domain's status doesn't allow renewal, for example because it already expired. Run `gddy domain get example.com` to check its status.
- **Quote changed**: you renewed the domain another way, or its price changed, after you quoted. Quote again.
- **Quote already used**: the renewal might have gone through. Check the expiry date with `gddy domain get example.com` before you quote again, so you don't renew twice.

### Renew automatically instead

To have GoDaddy renew a domain for you before it expires, turn on auto-renew with `gddy domain auto-renew set example.com --enable`. Go to `gddy guide domain-settings` for the details.

## Related

- `gddy guide domain-settings`: turn auto-renew on or off and change other settings on a domain you own
- `gddy guide domain-purchase`: find, quote, and register a new domain
