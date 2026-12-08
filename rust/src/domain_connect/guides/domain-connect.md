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

## Concepts

Two values identify a template. The **provider ID** is a domain name you own, for example `acme.com`. The **service ID** is a short name for one service you offer, for example `email` or `managed-wordpress`. Together they name the file: `acme.com.email.json`.

Every template also names a **signing key domain**, the domain that publishes the signing key. `init` sets it to `secureserver.net`.

The first account to submit a template for a provider ID owns it. After that, only that account can add services under it or change an existing one, and a change needs a higher `version` in the file.

A record value can stay the same, for example `mail.acme.com`, or it can be a variable that takes its value when a customer applies the template to a domain. Wrap a variable in `%` characters, for example `%ip%`.

## Create and submit the template in one command

`create` writes the template file, checks it and submits it:

```
gddy domain-connect template create
```

In a terminal, `create` asks for the provider and service details, then for the records. After the last record, it saves the file, checks the template and asks whether to submit it. Answer no to keep the file and submit it later with `template submit`.

`create` doesn't submit a template that isn't ready. It lists the issues and exits with an error. The file stays in place, so you can fix it and run `template submit`.

In a script, pass everything as flags and add `--confirm`, because nothing can ask you first:

```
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

`create` takes the same flags as `init`. Go to the "Create the template" section later in this guide for the list. `create --dry-run` runs the checks without writing the file or submitting anything.

The next three sections cover each step on its own.

AI assistants: `template create` publishes the template in a public pull request and claims the provider ID for the signed-in account. Before passing --confirm, show the user the provider and service IDs and the records, and get their explicit confirmation. Do not infer it from a request to create a template. Use --non-interactive, since the prompts need a terminal, and ask the user for the provider and service details instead of inventing them.

## Create the template

In a terminal, `init` asks for the provider and service details and then for the records:

```
gddy domain-connect template init
```

In a script, pass everything as flags:

```
gddy domain-connect template init \
  --non-interactive \
  --provider-id acme.com \
  --provider-name "Acme Corp" \
  --service-id email \
  --service-name "Acme Email" \
  --add-mx "value=mail.acme.com,priority=10" \
  --add-txt "data=v=spf1 include:_spf.acme.com ~all"
```

`init` needs the four provider and service flags. With `--non-interactive`, it stops with an error that names each one you leave out.

`init` doesn't ask for optional settings, for example a description, a logo, a group ID or your own signing key domain. Set them with flags, or edit the file before you submit it. Run `gddy domain-connect template init --help` for the full list of flags. For example, `--sync-pub-key-domain keys.acme.com` replaces the default signing key domain.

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

In an A or AAAA record, `value` is either an address or a variable name. `value=192.0.2.1` stays an address, and `value=ip` becomes the variable `%ip%`.

`ttl`, `priority`, `weight` and `port` each take a whole number or a variable, for example `ttl=%ttl%`.

`init` leaves an existing file alone. Pass `--force` to replace it, or `--dry-run` to see the template without writing it. The file is plain JSON, so you can also edit it by hand.

## Check the template

```
gddy domain-connect template validate acme.com.email.json
```

`validate` changes nothing, so run it as often as you like. The outcome is one of:

| Outcome | Meaning |
|---|---|
| `READY` | The template is ready to submit |
| `INVALID` | The template has problems. Each issue names the field and how to fix it |
| `BLOCKED` | The provider ID belongs to another account, or you need to raise the version |

Fix the file and run `validate` again until the outcome is `READY`.

## Submit the template

```
gddy domain-connect template submit acme.com.email.json
```

`submit` runs the same checks, then publishes the template and opens a pull request on the public Domain Connect templates repository. If you already have one open for this service, `submit` updates it instead. The output gives the pull request link, which is where the review happens.

A template that isn't ready isn't submitted: the command lists the issues and exits with an error. `submit --dry-run` runs the checks and reports the outcome without submitting anything.

A submitted template is ready to use at GoDaddy. Other registrars each onboard a template themselves, so work with them after the pull request is merged.

The output also gives the HTML that puts the template on your own site. Go to the "Embed the template" section later in this guide.

Submitting is public and can't be undone from the CLI. There's nothing else to manage from the CLI after that. Follow the review on the pull request. To change the template, edit the file and submit it again.

AI assistants: submitting publishes the template in a public pull request and claims the provider ID for the signed-in account. Show the user the file and the provider and service IDs, and get their explicit confirmation before running `template submit`. Do not infer it from a request to create or check a template. Use `template init --non-interactive`, since the prompts need a terminal, and ask the user for the provider and service details instead of inventing them.

## Embed the template

After a template is submitted, `submit` or `create` prints the HTML that lets customers connect a domain from your own site. It has two parts. Add both to a page.

The script defines the component:

```
<script src="https://img1.wsimg.com/DCCDomainsWeb/DomainsManagement/gd-domain-connect/0.1.8/gd-domain-connect.js"></script>
```

The component shows a button that starts the connection. The command fills it in from your template. For example, a template for `acme.com` and `email` that has the variable `%ip%` gives:

```
<gd-domain-connect
  domain="your custom domain to connect"
  provider-id="acme.com"
  service-id="email"
  params='{"ip":"%ip%"}'>
</gd-domain-connect>
```

Replace each placeholder before a customer opens the page. `domain` is the customer's domain name, for example `customer-domain.com`. `params` has one entry for each variable in the template, and each `%name%` value marks where the customer's value goes. A template with no variables has no `params`.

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
