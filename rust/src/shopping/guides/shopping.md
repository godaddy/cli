---
summary: Find GoDaddy products and domain names, create a checkout session, complete purchase, and review orders.
---

# Shopping for GoDaddy Products

Use `gddy shopping` to find GoDaddy products, order them, add selected purchase options to a checkout session, and review completed purchases. Add the global `--output json` flag to any command to print JSON.

## Concepts

The following terms and concepts are relevant to shopping for GoDaddy products:

**Product and purchase option**: a product can have multiple purchase options. Choose the purchase option with the features, term, and price you want.

**Checkout session**: your cart. It holds the purchase options you intend to purchase, and the `shopping checkout` commands manage it.

**Payment methods**: a checkout session can show eligible saved payment methods. Their availability can depend on the checkout session, including its currency.

**Agreements**: a checkout session can include required agreements. Review every agreement and its link before placing an order.

**Links**: a checkout session includes important links, for example terms, privacy, refund, shipping, or help information. Review every listed link before placing an order.

**Order**: complete a checkout session to create an order.

## Find a product

List the categories, search, then get or look up the product you want.

1. List the supported product categories:

   ```bash
   gddy shopping catalog category
   # Fetch current categories instead of using the six-hour cache:
   gddy shopping catalog category --refresh
   ```

2. Search all available products or use a text query, and set the number of products (not purchase options) with `--limit`:

   ```bash
   gddy shopping catalog search
   gddy shopping catalog search --query hosting --currency GBP --limit 3
   ```

3. (_Optional_) Narrow the results with `--category`, and repeat it when more than one category applies:

   ```bash
   gddy shopping catalog search --category webHosting --category email
   ```

4. Get or look up a product by its product ID, and note the purchase option ID you want to buy:

   ```bash
   gddy shopping catalog get <product-id> --currency GBP
   gddy shopping catalog lookup <product-id> --currency GBP
   ```

Use that purchase option ID when you create a checkout session. The currency you request with `--currency` is a preference. The currency returned with the price is authoritative.

## Set a default currency

If you always shop in one currency, you can save it so the catalog and `checkout create` commands use it without `--currency`.

- Save your currency:

  ```bash
  gddy config set currency GBP
  ```

Undo it with `gddy config unset currency`. `catalog search`, `catalog get`, `catalog lookup` and `checkout create` then use it unless you pass `--currency` or set the `GDDY_CURRENCY` environment variable. The order of precedence is the flag, then the environment variable, then your saved setting. `checkout update` changes a session's currency only when you pass `--currency`, so a saved setting never re-prices an existing checkout session.

## Create and review a checkout session

A checkout session collects a set of items you intend to buy and configures your purchasing options. It tracks the items you've selected, the total price, the terms you must agree to, and links to important information about your purchase. The following procedure creates, reviews, and modifies your checkout session.

1. Create a checkout session with one selected purchase option, and add buyer details when the product or payment method needs them:

   ```bash
   gddy shopping checkout create \
     --item <purchase-option-id> \
     --currency GBP \
     --buyer-first-name Jane \
     --buyer-last-name Doe \
     --buyer-email jane.doe@example.com
   ```

2. (_Optional_) Add a payment method, which opens the payment-method page in your browser:

   ```bash
   gddy payment-method add
   ```

3. Get the checkout session to list its eligible payment methods, five by default or all with `--show-all-payment-instruments`:

   ```bash
   gddy shopping checkout get <checkout-id> --show-all-payment-instruments
   ```

4. (_Optional_) Update the checkout session, for example to select an eligible saved payment method:

   ```bash
   gddy shopping checkout update <checkout-id> \
     --payment-instrument <payment-instrument-id> \
     --show-all-payment-instruments
   ```

You can select only one payment method. Provide its ID when you create or update the checkout session. If the requested method isn't selected after an update, the CLI reports it as ineligible.

## Buy more than one item in a checkout session

To buy more than one product, or more than one of an option, list every purchase option when you create the checkout session.

- Repeat `--item` for each purchase option, and append `=QUANTITY` to buy more than one of an option:

  ```bash
  gddy shopping checkout create \
    --item <purchase-option-id> \
    --item <other-purchase-option-id>=2
  ```

## Change a checkout session

To add, remove or change items, or to change other details, update the checkout session.

- Run `checkout update` with every item you want to keep, because `--item` replaces all items:

  ```bash
  gddy shopping checkout update <checkout-id> \
    --item <purchase-option-id> \
    --buyer-email jane.doe@example.com
  ```

An update preserves the current writable checkout state and applies only the changes you provide. A currency change can make a selected payment method ineligible. If that happens, select another eligible method with `--payment-instrument`.

`checkout update` accepts `--domain` too. Like `--item`, it replaces all items in the checkout session, so list every item and domain you want to keep:

```bash
gddy shopping checkout update <checkout-id> --domain example.com --domain example.net
```

## Buy a domain name

Check a domain name, add it to a checkout session, then place the order. To choose a domain's registration settings, for example privacy or contacts, use `gddy domain quote` and `gddy domain purchase` instead, and go to `gddy guide domain-purchase` for the full flow.

1. Check the availability and price of one or more domain names, and repeat `--domain` for each name:

   ```bash
   gddy shopping catalog search --domain example.com --domain example.net
   ```

2. Add an available domain name to a new checkout session, with a registration term or other products if you want them:

   ```bash
   # Add one domain name
   gddy shopping checkout create --domain example.com

   # Choose a registration term and add another product
   gddy shopping checkout create --domain example.com:2yr --item <purchase-option-id>
   ```

3. Review the checkout session and place the order as for any other product, which the "Complete the checkout session" section later in this guide describes.

## Complete the checkout session

Completing a checkout session places the order. The `--agree` flag indicates that you've read and accepted the required agreements. The `--confirm` flag takes the confirmation code from your review, and it places the order only if the checkout session still matches what you reviewed.

AI assistants: Before using `--agree` or completing checkout, show the end user the checkout session's items (with quantities and terms), selected payment method, final total (including all fees), each required agreement's title AND link, and every important link. Then obtain their explicit confirmation to proceed. Do not summarize an agreement by name only — the user must be able to click through and read it. Do not infer approval from a request to purchase. Pass `--confirm` only with the confirmation code from the review the user approved. If the checkout session changes, show the user what changed and get their approval again before using the new code.

1. (_Optional_) Select the saved payment method for the order, if the checkout session doesn't already show the one you want:

   ```bash
   gddy shopping checkout update <checkout-id> --payment-instrument <payment-instrument-id>
   ```

2. Review the checkout session, its items, its payment method, required agreements, and every important link, and note its confirmation code:

   ```bash
   gddy shopping checkout get <checkout-id>
   ```

3. Complete the checkout session with the confirmation code:

   ```bash
   gddy shopping checkout complete <checkout-id> --agree --confirm <confirmation-code>
   ```

The `--payment-instrument` flag on checkout completion only works when the checkout session has no payment method selected. If you pass a different method than the selected one, the command fails and doesn't place the order. To change the method, select it with `checkout update` and review the session again, because the confirmation code covers the selected method.

## Add a custom billing address to an order

You only need a custom billing address if you don't want to use the one saved with your payment method. Provide it as a JSON object. It accepts one or more of these fields: `first_name`, `last_name`, `phone_number`, `street_address`, `extended_address`, `address_locality` (city or locality), `address_region` (state or province), `postal_code`, and `address_country`. The review and consent steps in the "Complete the checkout session" section earlier in this guide still apply.

- Complete the checkout session with `--billing-address`:

  ```bash
  gddy shopping checkout complete <checkout-id> --agree --confirm <confirmation-code> \
    --billing-address '{
      "street_address":"123 Main St",
      "address_locality":"Mountain View",
      "address_region":"CA",
      "postal_code":"94043",
      "address_country":"US"
    }'
  ```

## Review an order

A newly placed order can take a few seconds to become available.

1. (_Optional_) If you only have the checkout session ID, get the order ID from the completed checkout session:

   ```bash
   gddy shopping checkout get <checkout-id>
   ```

2. Get the order, and use `--wait` to keep checking until it's available:

   ```bash
   gddy shopping order get <order-id> --wait --wait-timeout 15
   ```

## Related

- `gddy guide domain-purchase`: quote and register a domain on its own
