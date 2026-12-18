---
summary: Publish a Domain Connect template so customers can connect a domain to your service in one step
---

# Publish a Domain Connect template with `gddy`

A Domain Connect template lists the DNS records your service needs. After you publish it, a customer can connect their domain to your service in one step instead of copying records by hand. `gddy domain-connect template` takes a template from nothing to a public pull request, in one command or one step at a time:

| Command | Effect | Purpose |
|---|---|---|
| `template create` | Writes a local file, then submits publicly | Do all three steps in one command |
| `template init` | Writes a local file | Create the template file |
| `template validate` | No | Check the file and get a list of problems |
| `template submit` | Yes, publicly | Publish the template for review |

After you submit a template, `gddy domain-connect widget-host` registers the hostnames of the pages on your own site that let customers connect a domain. Go to the "Register the hostnames that show the widget" section later in this guide.

AI assistants: go to the "Plan the template for your service" section at the end of this guide before you ask the user anything.

## Concepts

Two values identify a template. The **provider ID** is a domain name you own, for example `acme.com`. The **service ID** is a short name for one service you offer, for example `email` or `website-builder`. Together they name the file: `acme.com.email.json`.

Every template also names a **signing key domain**, the domain that publishes the signing key. `init` sets it to `domain-attach.api.secureserver.net`.

The first account to submit a template for a provider ID owns it. After that, only that account can add services under it or change an existing one, and a change needs a higher `version` in the file.

A record value can stay the same, for example `mail.acme.com`, or it can be a variable that takes its value when a customer applies the template to a domain. Wrap a variable in `%` characters, for example `%ip%`.

The **widget** is the component that you add to your own site, so a customer can connect a domain from there. It works only on a page whose hostname you registered. A **wildcard**, for example `*.acme.com`, registers every subdomain of `acme.com` in one entry.

## Create and submit the template in one command

`create` writes, checks, then submits the template file. In a terminal, it asks for the provider and service details, then for the records. After you input the last record, it saves the file and checks the template. Then it asks whether to submit it. Answer no to keep the file and submit it later with `template submit`.

- Run `create`, either in a terminal or in a script:

  ```
  # In a terminal
  gddy domain-connect template create

  # In a script
  gddy domain-connect template create \
    --non-interactive \
    --provider-id acme.com \
    --provider-name "Acme Corp" \
    --service-id email \
    --service-name "Acme Email" \
    --add-mx "value=mail.acme.com,priority=10" \
    --add-txt "data=v=spf1 include:_spf.acme.com ~all" \
    --confirm
  ```

In a script, pass everything as flags and add `--confirm`, because nothing can ask you first.

`create` doesn't submit a template that isn't ready. It lists the issues and exits with an error. The file stays in place, so you can fix it and run `template submit`.

`create` takes the same flags as `init`, and its prompts ask the same questions. Go to the "Create the template" section later in this guide for both. `create --dry-run` runs the checks without writing the file or submitting anything.

The next three sections cover each step on its own.

AI assistants: `template create` publishes the template in a public pull request and claims the provider ID for the signed-in account. Before passing --confirm, show the user the provider and service IDs and the records, and get their explicit confirmation. Do not infer it from a request to create a template. Use --non-interactive, since the prompts need a terminal, and ask the user for the provider and service details instead of inventing them.

## Create the template

`init` writes the template file. In a terminal, it asks for the provider and service details and then for the records.

- Run `init`, either in a terminal or in a script:

  ```
  # In a terminal
  gddy domain-connect template init

  # In a script
  gddy domain-connect template init \
    --non-interactive \
    --provider-id acme.com \
    --provider-name "Acme Corp" \
    --service-id email \
    --service-name "Acme Email" \
    --add-mx "value=mail.acme.com,priority=10" \
    --add-txt "data=v=spf1 include:_spf.acme.com ~all"
  ```

The prompts ask for the first record straight away, then offer another after each one. They list each record type by what it does, for example `Receive email (MX)`. If you answer yes by mistake, pick `No more records` from the list of record types. The records you already added stay in the template.

For each record, the prompts ask which name it's for. Press Enter for the domain itself, or enter a subdomain, for example `www`. For most record types, they then ask whether the value is the same for every customer. Answer yes, and they ask for the value. Answer no, and `init` writes a variable in its place and tells you its name, for example `%ip%`. When another record already uses that name, the new variable gets a number, for example `%ip2%`. The prompts don't ask this question for an SPFM or CAA record. They ask for its value.

To leave out a record you started, press Esc at any of its questions. The prompts go back to the offer, and the records you already added stay in the template. Esc at the offer cancels the command, and so does Esc during the first record. A cancelled command writes nothing.

The list of record types leaves out `REDIR301`, `REDIR302` and `APEXCNAME`. To add one of those, pass its `--add-<type>` flag or edit the file.

`init` needs the four provider and service flags. With `--non-interactive`, it stops with an error that names each one you leave out.

`init` doesn't ask for optional settings, for example a logo or a group ID. Set them with flags, or edit the file before you submit it. Run `gddy domain-connect template init --help` for the full list of flags. For example, `--sync-pub-key-domain keys.acme.com` replaces the default signing key domain.

The prompts don't ask for a record's TTL or priority. They set the TTL to 3600 seconds and the priority of an MX or SRV record to 10. Priority puts records of one type in order, so the prompts do ask for it when you add a second MX or SRV record.

With `--advanced`, the prompts also ask for the optional settings. They ask for each setting that no flag gave, before the records. For each record, they also ask for its TTL and priority, and for its optional values. They ask for a record's value in one question, and you enter a variable yourself where the value differs for each customer. Each optional question ends with `(optional)`. Press Enter to leave a setting out, or to keep the default that the question shows, for example 3600 seconds for the TTL. With `--non-interactive`, `--advanced` changes nothing, because flags already set every setting there.

There's one `--add-<type>` flag per record type, and you can repeat each. Its value is a list of `key=value` pairs separated by commas. `host` defaults to `@`, the root of the domain, and `ttl` defaults to 3600 seconds.

| Flag | Keys | Example |
|---|---|---|
| `--add-a`, `--add-aaaa` | `host`, `value`, `ttl` | `host=www,value=ip` |
| `--add-cname`, `--add-ns`, `--add-apexcname` | `host`, `value`, `ttl` | `host=www,value=sites.acme.com` |
| `--add-mx` | `host`, `value`, `priority`, `ttl` | `value=mail.acme.com,priority=10` |
| `--add-txt` | `host`, `data`, `ttl`, `mode`, `prefix` | `host=_dmarc,data=v=DMARC1; p=none` |
| `--add-caa` | `host`, `data`, `ttl` | `data=0 issue "letsencrypt.org"` |
| `--add-spfm` | `host`, `rules`, `ttl` | `rules=include:_spf.acme.com` |
| `--add-srv` | `service`, `protocol`, `name`, `target`, `priority`, `weight`, `port`, `ttl` | `service=_sip,protocol=_tcp,target=sip.acme.com,port=5060` |
| `--add-redir301`, `--add-redir302` | `host`, `target` | `target=https://www.acme.com` |

Every record also accepts `group` and `essential`. `essential` is `Always` (the record must stay in place) or `OnApply` (the customer may remove it later). `--group-id` and `--essential` set them for every record that doesn't set its own.

A group ID ties related records together, so it has no meaning in a template with one record. `init` leaves the group ID out of a one-record template and adds a warning to the output.

In an A or AAAA record, `value` is an address or a variable. `value=192.0.2.1` stays an address, and `value=%ip%` is a variable. A plain name is short for a variable, so `value=ip` becomes `%ip%`. `init` rejects any other value, for example an incomplete address or a host name. The prompts accept a plain name only with `--advanced`. Without it, they ask for an address.

In the other record types, a value can hold a variable anywhere, for example `value=mail.%region%.acme.com`.

`ttl`, `priority`, `weight` and `port` each take a whole number. They don't take a variable.

`init` leaves an existing file alone. Pass `--force` to replace it, or `--dry-run` to see the template without writing it. The file is plain JSON, so you can also edit it by hand.

## Check the template

`validate` checks a template file for errors. It doesn't change anything, so you can run it as often as you like.

- Run `validate` with the template file:

  ```
  gddy domain-connect template validate acme.com.email.json
  ```

The outcome is one of:

| Outcome | Meaning |
|---|---|
| `READY` | The template is ready to submit |
| `INVALID` | The template has problems. Each issue names the field and how to fix it |
| `BLOCKED` | The provider ID belongs to another account, or you need to raise the version |

Fix the file and run `validate` again until the outcome is `READY`.

## Submit the template

`submit` publishes the template for review.

- Run `submit` with the template file:

  ```
  gddy domain-connect template submit acme.com.email.json
  ```

`submit` runs the same checks, then publishes the template and opens a pull request on the public Domain Connect templates repository. If you already have one open for this service, `submit` updates it instead. The output gives the pull request link, which is where the review happens.

A template that isn't ready isn't submitted: the command lists the issues and exits with an error. `submit --dry-run` runs the checks and reports the outcome without submitting anything.

A submitted template is ready to use at GoDaddy. Other registrars each onboard a template themselves, so work with them after the review merges the pull request.

The output also gives the HTML that puts the template on your own site. Go to the "Embed the template" section later in this guide.

Submitting is public and can't be undone from the CLI. There's nothing else to manage from the CLI after that. Follow the review on the pull request. To change the template, edit the file and submit it again.

AI assistants: submitting publishes the template in a public pull request and claims the provider ID for the signed-in account. Show the user the file and the provider and service IDs, and get their explicit confirmation before running `template submit`. Do not infer it from a request to create or check a template. Use `template init --non-interactive`, since the prompts need a terminal, and ask the user for the provider and service details instead of inventing them.

## Embed the template

After completion, the `submit` and `create` commands print HTML snippets that you can embed on your website to let your customers connect their domain to your services. The first snippet is a script that defines a web component. The second is the component itself, a button for starting the domain connection process. Add both to your page.

1. Add the script that defines the component:

   ```
   <script src="https://img1.wsimg.com/DCCDomainsWeb/DomainsManagement/gd-domain-connect/0.1.8/gd-domain-connect.js"></script>
   ```

2. Add the component, which shows a button that starts the connection:

   ```
   <gd-domain-connect
     domain="your custom domain to connect"
     provider-id="acme.com"
     service-id="email"
     params='{"ip":"%ip%"}'>
   </gd-domain-connect>
   ```

3. Replace the `domain` placeholder, and the value of each variable in `params`, before a customer opens the page.

`domain` is the customer's domain name, for example `customer-domain.com`. `params` has one entry for each variable in the template, and each `%name%` value marks where the customer's value goes. A template with no variables has no `params`.

The component needs `domain`, `provider-id` and `service-id`. The other settings are optional:

| Attribute | Purpose | Example |
|---|---|---|
| `host` | Connect a subdomain instead of the root of the domain | `host="shop"` |
| `state` | A value of your own that comes back with every event | `state="site-42"` |
| `label` | Text for the button | `label="Connect my domain"` |
| `locale` | Language for the button, in place of the page's language | `locale="fr-FR"` |
| `mode` | How the connection opens: `auto`, `popup` or `redirect` | `mode="redirect"` |
| `timeout` | Seconds to wait for the outcome, from 30 to 3600 | `timeout="900"` |

The component reports the outcome as events on the page: `connectsuccess`, `connecterror`, `connectcancel` and `connectprogress`. The `detail` of each event carries the `domain` and your `state`.

The component works only on a page whose hostname you registered. Go to the "Register the hostnames that show the widget" section later in this guide.

## Register the hostnames that show the widget

The component from the "Embed the template" section earlier in this guide is the Domain Connect widget. It works only on a page whose hostname you registered. `gddy domain-connect widget-host` adds, lists and removes those hostnames:

| Command | Purpose |
|---|---|
| `widget-host add` | Register one or more hostnames |
| `widget-host list` | List the hostnames you registered |
| `widget-host delete` | Remove one or more hostnames |

Submitting a template registers its provider ID for you. That entry covers the provider ID alone, so a page at `www.acme.com` or `shop.acme.com` needs an entry of its own. If `list` doesn't show the provider ID after you submit, register it with `add`.

Go to the [Domain Connect widget terms and conditions](https://domainconnect.godaddy.com/widget/onboard) for the terms that apply when you use the widget.

### Register a hostname

`add` registers each hostname you give it.

- Run `add` with the hostname of each page that shows the widget:

  ```
  gddy domain-connect widget-host add shop.acme.com '*.acme-sites.com'
  ```

Give the name alone, without `https://`, a port, or a path. A wildcard, for example `*.acme-sites.com`, covers every subdomain of `acme-sites.com`, but not `acme-sites.com` itself. Put a wildcard in quotes, so your shell doesn't expand the `*`.

The output lists what happened to each hostname: `added`, or `already registered` for one you had before. The widget can take a minute or two to start working on a new hostname.

An account can register a limited number of hostnames, and `add` tells you when you reach that limit. A wildcard covers every subdomain with one entry.

If `add` can't register a hostname, it exits with an error that says what happened to each one. A hostname that failed isn't registered, so run `add` again for it.

`add --dry-run` checks the hostnames without registering anything. It doesn't check the limit.

### List your hostnames

`list` shows every hostname you registered, sorted by name, with the time you registered it.

- Run `list`:

  ```
  gddy domain-connect widget-host list
  ```

Submitting a template adds its provider ID to this list. If one is missing, register it with `add`.

### Remove a hostname

`delete` removes each hostname you give it. It doesn't ask first, so check the list before you run it.

- Run `delete` with each hostname, exactly as `list` shows it:

  ```
  gddy domain-connect widget-host delete shop.acme.com '*.acme-sites.com'
  ```

The widget stops working on pages at a removed hostname, unless another entry covers it. Removing a wildcard removes that one entry. It doesn't remove a subdomain that you registered on its own.

The widget can keep working on a removed hostname for a minute or two. It also keeps working there while another account has the same hostname registered.

The output lists what happened to each hostname: `removed`, or `not registered` for one that wasn't in your list. If `delete` can't remove a hostname, it exits with an error that says what happened to each one. A hostname that failed is still registered, so run `delete` again for it.

`delete --dry-run` shows what it would remove without removing anything.

## Plan the template for your service

Start here when you know what your service does but not which DNS records it needs. This section takes you from a description of the service to a submitted template.

### Start from the service

Begin with what your service does for a customer's domain, not with the template's fields. Two things get most of what you need:

- Write down what the service does for a customer's domain. Common answers are hosting a website, receiving or sending email, and proving that a domain belongs to someone.
- Collect the setup instructions that list the DNS records customers add today. The template holds the same records.

Also decide whether the template is new or a change to one you already submitted. For a change, edit the existing file and raise its `version`. Don't start over with `init`.

The template needs four details:

| The template needs | Use |
|---|---|
| Provider ID | The domain name your company owns, for example `acme.com`. The first account to submit a template under it owns it. |
| Provider name | Your company's name as customers know it. |
| Service ID | A short label from what the service does, for example `email`. |
| Service name | The provider name plus the service, for example "Acme Email". |

### Turn the service into records

Pick the records from what your service does, and note which values differ for each customer. Use these as starting points:

| The service | Records to use | Usually a variable |
|---|---|---|
| Hosts a website at an IP address | A, plus AAAA when there's an IPv6 address | The address, when each customer gets their own |
| Hosts a website behind a host name | CNAME on `www` or another subdomain | The target, when it differs per customer |
| Receives email | MX | Nothing, when every customer uses the same mail servers |
| Sends email | SPFM for the sender rules, and CNAME or TXT for each DKIM key | The DKIM key or its selector |
| Proves that a domain belongs to someone | TXT | The verification code |
| Lets a certificate authority issue certificates | CAA | Nothing |

These choices are easy to get wrong:

- **Fixed value or variable**: a value that's the same for every customer stays fixed. A value that differs per customer becomes a variable, for example `%ip%`. Keep each variable small: `%region%.mail.acme.com` is better than one variable for the whole host name, because a template with more fixed text is safer.
- **SPFM or TXT for sender rules**: a domain can have only one SPF record. An SPFM record holds your rules alone, and the DNS provider merges them with the rules of the customer's other services. A TXT record that starts with `v=spf1` isn't merged. Use SPFM.
- **Root or subdomain**: the Domain Connect standard doesn't allow a CNAME or NS record at the root of the domain (`@`), unless the template requires a host. `init` doesn't check this, so check it yourself. Put the record on a subdomain, for example `www`. When customers always connect a subdomain, pass `--host-required true` instead.
- **Numbers**: `ttl`, `priority`, `weight` and `port` are whole numbers. The defaults suit most services, so change them only when your instructions give other values.

Leave the optional settings out unless you need one. After you settle the records, two are worth adding. One is a logo (`--logo-url`). The other, when the template has variables, is a line that says what each one is (`--variable-description`).

### Show a draft and check it

Build the template with a dry run, review what it creates, then write the file and validate it. Without `--non-interactive`, `init` asks for the same details in the terminal.

1. Build the template from flags with `--dry-run`:

   ```
   gddy domain-connect template init \
     --non-interactive \
     --dry-run \
     --provider-id acme.com \
     --provider-name "Acme Corp" \
     --service-id email \
     --service-name "Acme Email" \
     --add-mx "value=mail.acme.com,priority=10" \
     --add-spfm "rules=include:_spf.acme.com" \
     --add-txt "data=acme-verification=%code%"
   ```

2. Review what the draft gives a customer's domain and which values are variables, which for this command is:

   - Mail for the domain goes to `mail.acme.com`.
   - The domain's sender rules gain `include:_spf.acme.com`.
   - A TXT record proves that the domain is theirs. Its code is the variable `%code%`, which your site supplies for each customer.

3. Change the flags you want to adjust, and repeat the dry run until the draft is right.
4. Run the same command without `--dry-run` to write the file.
5. Check the file with `validate`, which opens a browser window for sign-in if you haven't signed in yet:

   ```
   gddy domain-connect template validate acme.com.email.json
   ```

6. If the outcome isn't `READY`, fix the issues in the file and run `validate` again.

### Confirm before you submit

Submitting is public and can't be undone from the CLI, so check the template first.

1. Check the provider ID and the service ID, then every record.
2. Confirm that you accept what happens next: a public pull request opens, and the provider ID belongs to the signed-in account from then on.
3. Run `template submit`, or `template create` with `--confirm`.

### Finish the job

After a successful submit, follow the review on the pull request, and put the HTML from `embed` in the output on your site. Go to the "Submit the template" and "Embed the template" sections earlier in this guide for the details.

Then register the hostname of each page that shows the component. Go to the "Register the hostnames that show the widget" section earlier in this guide.
