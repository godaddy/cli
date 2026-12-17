//! `gddy domain-connect template init` — write a template file.

use std::path::{Path, PathBuf};

use cli_engine::{
    CommandContext, CommandResult, CommandSpec, InteractivityPolicy, NextAction, NextActionParam,
    RuntimeCommandSpec, TableColumn, Tier,
};
use serde_json::json;

use super::interactive::prompt_records;
use super::parsers::parse_records;
use super::settings::prompt_settings;
use super::types::{Essential, RecordKind, Template};
use crate::error::GddyError;
use crate::next_action::next_action;
use crate::output_schema::output_schema;

const SYSTEM: &str = "domain-connect";

/// The signing key domain a template is given unless `--sync-pub-key-domain`
/// names another. This is the only place it is written.
pub(super) const DEFAULT_SYNC_PUB_KEY_DOMAIN: &str = "domain-attach.api.secureserver.net";

output_schema!(InitOutput {
    "file": "string";
    "action": "string";
    "providerId": "string";
    "serviceId": "string";
    "recordCount": "number";
    "template": "object";
});

/// The flags that describe a template. `template create` takes the same ones.
#[derive(Debug, Clone, clap::Args)]
pub(super) struct InitArgs {
    // In a terminal, the help line of each of these four is also the
    // question asked when the flag is left out, so each is written to read
    // as one and uses no template field name.
    /// Your company's domain name, like acme.com
    #[arg(long = "provider-id", value_name = "DOMAIN", required = true, value_parser = parse_provider_id)]
    provider_id: String,

    /// Your company's name as customers see it, like "Acme Corp"
    #[arg(long = "provider-name", value_name = "NAME", required = true, value_parser = parse_required_text)]
    provider_name: String,

    /// A short label for the service you offer, like email or website-builder
    #[arg(long = "service-id", value_name = "ID", required = true, value_parser = parse_service_id)]
    service_id: String,

    /// That service's name as customers see it, like "Acme Email"
    #[arg(long = "service-name", value_name = "NAME", required = true, value_parser = parse_required_text)]
    service_name: String,

    /// What the template sets up, like "Points your domain at Acme hosting"
    #[arg(long = "description", value_name = "TEXT")]
    description: Option<String>,

    /// Replace the template file if it already exists
    #[arg(long = "force")]
    pub(super) force: bool,

    /// Also ask for the optional settings, like a description or a logo, and for each record's TTL and priority. Not needed with --non-interactive, where flags already set every setting
    #[arg(long = "advanced")]
    pub(super) advanced: bool,

    /// Link to your logo; an http or https URL ending in .jpg, .png or .svg
    #[arg(long = "logo-url", value_name = "URL")]
    logo_url: Option<String>,

    /// Describes the template's variables, like "ip: your server's IPv4 address"
    #[arg(long = "variable-description", value_name = "TEXT")]
    variable_description: Option<String>,

    /// Domain that publishes the signing key; set it only to use your own, like keys.acme.com
    #[arg(long = "sync-pub-key-domain", value_name = "DOMAIN", default_value = DEFAULT_SYNC_PUB_KEY_DOMAIN, value_parser = parse_sync_pub_key_domain)]
    sync_pub_key_domain: String,

    /// Domains customers can be sent back to after setup, comma-separated, like acme.com,app.acme.com
    #[arg(long = "sync-redirect-domain", value_name = "DOMAINS")]
    sync_redirect_domain: Option<String>,

    /// Turn off the in-browser (synchronous) setup flow for this template (true or false)
    #[arg(long = "sync-block", value_name = "BOOL")]
    sync_block: Option<bool>,

    /// Older form of --shared-provider-name; set both for DNS providers that only read this one (true or false)
    #[arg(long = "shared", value_name = "BOOL")]
    shared: Option<bool>,

    /// Let extra text be added to the provider name when the template is applied (true or false)
    #[arg(long = "shared-provider-name", value_name = "BOOL")]
    shared_provider_name: Option<bool>,

    /// Let extra text be added to the service name when the template is applied (true or false)
    #[arg(long = "shared-service-name", value_name = "BOOL")]
    shared_service_name: Option<bool>,

    /// Allow the template to be applied more than once to a domain (true or false)
    #[arg(long = "multi-instance", value_name = "BOOL")]
    multi_instance: Option<bool>,

    /// Warn customers about phishing when the template can't be signed (true or false)
    #[arg(long = "warn-phishing", value_name = "BOOL")]
    warn_phishing: Option<bool>,

    /// Require a host name when the template is applied (true or false)
    #[arg(long = "host-required", value_name = "BOOL")]
    host_required: Option<bool>,

    /// Add an A record (repeatable), like "host=@,value=192.0.2.1" or "host=www,value=ip,ttl=600"
    #[arg(long = "add-a", value_name = "RECORD")]
    add_a: Vec<String>,

    /// Add an AAAA record (repeatable), like "host=@,value=2001:db8::1" or "value=ip6"
    #[arg(long = "add-aaaa", value_name = "RECORD")]
    add_aaaa: Vec<String>,

    /// Add a CNAME record (repeatable), like "host=www,value=sites.acme.com"
    #[arg(long = "add-cname", value_name = "RECORD")]
    add_cname: Vec<String>,

    /// Add an MX record (repeatable), like "value=mail.acme.com,priority=10"
    #[arg(long = "add-mx", value_name = "RECORD")]
    add_mx: Vec<String>,

    /// Add a TXT record (repeatable), like "host=@,data=v=spf1 include:acme.com ~all"
    #[arg(long = "add-txt", value_name = "RECORD")]
    add_txt: Vec<String>,

    /// Add an SRV record (repeatable), like "service=_sip,protocol=_tcp,target=sip.acme.com,port=5060"
    #[arg(long = "add-srv", value_name = "RECORD")]
    add_srv: Vec<String>,

    /// Add an NS record (repeatable), like "host=shop,value=ns1.acme.com"
    #[arg(long = "add-ns", value_name = "RECORD")]
    add_ns: Vec<String>,

    /// Add SPF rules merged into the domain's SPF record (repeatable), like "rules=include:_spf.acme.com"
    #[arg(long = "add-spfm", value_name = "RECORD")]
    add_spfm: Vec<String>,

    /// Add a permanent redirect (repeatable), like "host=@,target=https://www.acme.com"
    #[arg(long = "add-redir301", value_name = "RECORD")]
    add_redir301: Vec<String>,

    /// Add a temporary redirect (repeatable), like "host=@,target=https://www.acme.com"
    #[arg(long = "add-redir302", value_name = "RECORD")]
    add_redir302: Vec<String>,

    /// Add an alias at the root of the domain (repeatable), like "value=sites.acme.com"
    #[arg(long = "add-apexcname", value_name = "RECORD")]
    add_apexcname: Vec<String>,

    /// Add a CAA record (repeatable), like "data=0 issue \"letsencrypt.org\""
    #[arg(long = "add-caa", value_name = "RECORD")]
    add_caa: Vec<String>,

    /// Group ID for every record that doesn't set its own with group=, like web. Left out when the template has only one record
    #[arg(long = "group-id", value_name = "ID")]
    group_id: Option<String>,

    /// Whether records must stay in place (Always) or can be removed after setup (OnApply)
    #[arg(long = "essential", value_enum, ignore_case = true)]
    essential: Option<Essential>,
}

pub(super) fn check_provider_id(provider_id: &str) -> Result<(), GddyError> {
    match crate::domain::common::validate_domain_name(provider_id) {
        Ok(normalized) if normalized == provider_id => Ok(()),
        _ => Err(GddyError::validation(format!(
            "'{provider_id}' isn't a lowercase domain name. Enter one such as acme.com."
        ))
        .with_fix("Use your company's domain name in lowercase, for example acme.com.")
        .with_system(SYSTEM)),
    }
}

pub(super) fn check_service_id(service_id: &str) -> Result<(), GddyError> {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    if !service_id.is_empty() && service_id.chars().all(allowed) {
        return Ok(());
    }
    Err(GddyError::validation(format!(
        "'{service_id}' can't be used as the label. Use only lowercase letters, digits, hyphens \
         and underscores."
    ))
    .with_fix("Use a short label such as email or website-builder.")
    .with_system(SYSTEM))
}

/// The domain's name in the form it is written to the template: lowercase.
pub(super) fn check_sync_pub_key_domain(domain: &str) -> Result<String, GddyError> {
    crate::domain::common::validate_domain_name(domain).map_err(|_| {
        GddyError::validation(format!(
            "Signing key domain '{domain}' must be a domain name, such as keys.acme.com."
        ))
        .with_fix(format!(
            "Pass a domain name to --sync-pub-key-domain, for example keys.acme.com, or leave \
             the flag out to use {DEFAULT_SYNC_PUB_KEY_DOMAIN}."
        ))
        .with_system(SYSTEM)
    })
}

pub(super) fn check_logo_url(logo_url: &str) -> Result<(), GddyError> {
    let path_ok = url::Url::parse(logo_url).ok().is_some_and(|parsed| {
        let path = parsed.path().to_ascii_lowercase();
        matches!(parsed.scheme(), "http" | "https")
            && [".jpg", ".png", ".svg"]
                .iter()
                .any(|extension| path.ends_with(extension))
    });
    if path_ok {
        return Ok(());
    }
    Err(GddyError::validation(format!(
        "Logo URL '{logo_url}' must be an http or https link to a .jpg, .png or .svg file."
    ))
    .with_fix("Pass a link such as https://acme.com/logo.svg to --logo-url.")
    .with_system(SYSTEM))
}

/// Value parsers. The engine's prompt recovery runs a required flag's parser
/// on each typed answer, so a bad value is explained and asked again, and the
/// same checks apply when a flag is given directly.
fn parse_provider_id(value: &str) -> Result<String, String> {
    let value = value.trim();
    check_provider_id(value)
        .map(|()| value.to_owned())
        .map_err(|problem| problem.to_string())
}

fn parse_service_id(value: &str) -> Result<String, String> {
    let value = value.trim();
    check_service_id(value)
        .map(|()| value.to_owned())
        .map_err(|problem| problem.to_string())
}

fn parse_sync_pub_key_domain(value: &str) -> Result<String, String> {
    check_sync_pub_key_domain(value).map_err(|problem| problem.to_string())
}

fn parse_required_text(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        Err("A value is required.".to_owned())
    } else {
        Ok(value.to_owned())
    }
}

/// Builds the template from the flags alone, checking each value.
pub(super) fn from_flags(args: &InitArgs) -> cli_engine::Result<Template> {
    // The parsers already checked these when the flags were read; checking
    // again keeps this safe to call with arguments built any other way.
    check_provider_id(&args.provider_id).map_err(GddyError::into_cli_error)?;
    check_service_id(&args.service_id).map_err(GddyError::into_cli_error)?;
    let sync_pub_key_domain =
        check_sync_pub_key_domain(&args.sync_pub_key_domain).map_err(GddyError::into_cli_error)?;
    if let Some(logo_url) = &args.logo_url {
        check_logo_url(logo_url).map_err(GddyError::into_cli_error)?;
    }

    let mut template = Template::from_basic_inputs(
        args.provider_id.clone(),
        args.provider_name.clone(),
        args.service_id.clone(),
        args.service_name.clone(),
        sync_pub_key_domain,
        args.description.clone(),
    );
    template.logo_url = args.logo_url.clone();
    template.variable_description = args.variable_description.clone();
    template.sync_redirect_domain = args.sync_redirect_domain.clone();
    template.sync_block = args.sync_block;
    template.shared = args.shared;
    template.shared_provider_name = args.shared_provider_name;
    template.shared_service_name = args.shared_service_name;
    template.multi_instance = args.multi_instance;
    template.warn_phishing = args.warn_phishing;
    template.host_required = args.host_required;

    let by_kind = [
        (RecordKind::A, &args.add_a),
        (RecordKind::Aaaa, &args.add_aaaa),
        (RecordKind::Cname, &args.add_cname),
        (RecordKind::Mx, &args.add_mx),
        (RecordKind::Txt, &args.add_txt),
        (RecordKind::Srv, &args.add_srv),
        (RecordKind::Ns, &args.add_ns),
        (RecordKind::Spfm, &args.add_spfm),
        (RecordKind::Redir301, &args.add_redir301),
        (RecordKind::Redir302, &args.add_redir302),
        (RecordKind::Apexcname, &args.add_apexcname),
        (RecordKind::Caa, &args.add_caa),
    ];
    for (kind, inputs) in by_kind {
        template.records.extend(parse_records(
            kind,
            inputs,
            args.group_id.as_deref(),
            args.essential,
        )?);
    }
    Ok(template)
}

/// Asks, when prompting is on, for what the flags left out. The engine has
/// already asked for any missing identity flag. DNS records are asked for
/// when no flag gave one; records given as flags are kept as they are.
/// Nothing optional is asked for unless `advanced` is set: a flag sets it, or
/// the file is edited afterward. Without prompts `advanced` changes nothing
/// and nothing is said about it: every setting is then a flag, so that run
/// already has what `advanced` adds.
pub(super) fn ask_for_the_rest(
    ctx: &CommandContext,
    advanced: bool,
    template: &mut Template,
) -> cli_engine::Result<()> {
    if !ctx.is_interactive() {
        return Ok(());
    }
    let prompter = ctx.prompter();
    // The guidance goes to stderr, as the engine's own line above its
    // questions does, so a redirected result stays clean.
    let notice = &mut std::io::stderr();
    if advanced {
        prompt_settings(prompter.as_ref(), notice, template)?;
    }
    if template.records.is_empty() {
        prompt_records(prompter.as_ref(), notice, template, advanced)?;
    }
    Ok(())
}

/// Said when a group ID was given but the template ended up with one record.
pub(super) const GROUP_ID_LEFT_OUT: &str = "The group ID was left out of the template: a group \
     ID only has meaning when a template has more than one record.";

/// The directory a template file is written to.
pub(super) fn working_dir() -> cli_engine::Result<PathBuf> {
    std::env::current_dir().map_err(|error| {
        GddyError::unexpected(format!("could not find the current directory: {error}"))
            .with_system(SYSTEM)
            .into_cli_error()
    })
}

fn file_name(template: &Template) -> String {
    format!("{}.{}.json", template.provider_id, template.service_id)
}

/// What a run reports, or the error it stops with, given whether the file
/// exists. Shared by the real and dry-run paths so they agree.
fn write_action(path: &Path, existed: bool, force: bool) -> cli_engine::Result<&'static str> {
    if existed && !force {
        return Err(
            GddyError::validation(format!("{} already exists.", path.display()))
                .with_fix("Pass --force to replace it, or move the existing file first.")
                .with_system(SYSTEM)
                .into_cli_error(),
        );
    }
    Ok(if existed { "overwritten" } else { "created" })
}

fn view_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("file", "File").no_truncate(true),
        TableColumn::new("action", "Action"),
        TableColumn::new("providerId", "Provider"),
        TableColumn::new("serviceId", "Service"),
        TableColumn::new("recordCount", "Records"),
    ]
}

fn next_actions(file: &str) -> Vec<NextAction> {
    vec![
        next_action(
            "domain-connect template validate <file>",
            "Check the template for problems before submitting it",
        )
        .with_param("file", NextActionParam::value(file)),
    ]
}

/// Writes the template into `dir`, and returns the file's path and what
/// happened to it. A dry run makes the same checks, writes nothing, and says
/// what it would have done.
pub(super) fn write_file(
    template: &Template,
    dir: &Path,
    force: bool,
    dry_run: bool,
) -> cli_engine::Result<(PathBuf, &'static str)> {
    check_provider_id(&template.provider_id).map_err(GddyError::into_cli_error)?;
    check_service_id(&template.service_id).map_err(GddyError::into_cli_error)?;
    let path = dir.join(file_name(template));
    let existed = path.exists();
    let action = write_action(&path, existed, force)?;
    let contents = template.to_json_pretty().map_err(|error| {
        GddyError::unexpected(format!("could not encode the template: {error}"))
            .with_system(SYSTEM)
            .into_cli_error()
    })?;
    if dry_run {
        let preview = if existed {
            "would overwrite"
        } else {
            "would create"
        };
        return Ok((path, preview));
    }
    std::fs::write(&path, format!("{contents}\n")).map_err(|error| {
        GddyError::unexpected(format!("could not write {}: {error}", path.display()))
            .with_fix("Check that you can write to this directory, then run the command again.")
            .with_system(SYSTEM)
            .into_cli_error()
    })?;
    Ok((path, action))
}

/// Writes the template into `dir` and builds the command result.
fn write_template(
    template: &Template,
    dir: &Path,
    force: bool,
    dry_run: bool,
) -> cli_engine::Result<CommandResult> {
    let (path, action) = write_file(template, dir, force, dry_run)?;
    let file = path.display().to_string();
    let result = CommandResult::new(json!({
        "file": file,
        "action": action,
        "providerId": template.provider_id,
        "serviceId": template.service_id,
        "recordCount": template.records.len(),
        "template": template,
    }));
    Ok(if dry_run {
        result.with_dry_run()
    } else {
        result.with_next_actions(next_actions(&file))
    })
}

/// Writes the finished template. A group ID is dropped here, once every
/// record is known, and the result says so when one was.
fn finish(
    mut template: Template,
    dir: &Path,
    force: bool,
    dry_run: bool,
) -> cli_engine::Result<CommandResult> {
    let group_id_left_out = template.ungroup_lone_record();
    let result = write_template(&template, dir, force, dry_run)?;
    Ok(if group_id_left_out {
        result.with_warning(GROUP_ID_LEFT_OUT)
    } else {
        result
    })
}

async fn run(ctx: CommandContext, args: InitArgs) -> cli_engine::Result<CommandResult> {
    let mut template = from_flags(&args)?;
    ask_for_the_rest(&ctx, args.advanced, &mut template)?;
    finish(template, &working_dir()?, args.force, ctx.dry_run())
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<InitArgs, _, _, _>(
        CommandSpec::from_args::<InitArgs>("init", "Create a Domain Connect template file")
            .with_long(
                "Write a Domain Connect template to <provider-id>.<service-id>.json in the \
                 current directory. A template lists the DNS records your service needs, so \
                 customers can connect their domain to it in one step.\n\
                 \n\
                 In a terminal, the command asks for any provider or service detail the \
                 flags leave out, then for the DNS records when no --add-<type> flag gives \
                 one. The prompts list each record type by what it's for, and offer every \
                 type except REDIR301, REDIR302 and APEXCNAME; add one of those with its \
                 --add-<type> flag. For most record types they ask whether the value is the \
                 same for every customer. Answer no, and the command writes a variable in \
                 its place and tells you its name.\n\
                 \n\
                 It doesn't ask for \
                 optional settings like a description, a logo or a group ID: set \
                 those with flags, or edit the file afterward. It doesn't ask for a \
                 record's TTL or priority either. It sets the TTL to 3600 seconds and \
                 the priority to 10. It does ask for the priority of a second MX or \
                 SRV record, because priority puts those in order. With --advanced it \
                 asks for these too, and it takes each record's value in one question, \
                 where you enter a variable like %ip% yourself. Each optional question \
                 ends with (optional), and \
                 Enter leaves the setting out. The TTL and priority questions show \
                 their defaults, and Enter keeps them. With --non-interactive it builds the \
                 template from flags alone, so --advanced changes nothing there. An existing \
                 file is left alone unless you pass --force.\n\
                 \n\
                 Each --add-<type> flag takes key=value pairs separated by commas. An \
                 unknown key is rejected and the error lists the keys that record type \
                 accepts. In an A or AAAA record, value is an address or a variable: \
                 \"value=%ip%\", or \"value=ip\" for short, is filled in when the \
                 template is applied. ttl, priority, weight and port take whole numbers \
                 only.\n\
                 \n\
                 A group ID ties related records together, so a template that has only one \
                 record leaves it out.\n\
                 \n\
                 Example:\n\
                   gddy domain-connect template init \\\n\
                     --non-interactive \\\n\
                     --provider-id acme.com \\\n\
                     --provider-name \"Acme Corp\" \\\n\
                     --service-id email \\\n\
                     --service-name \"Acme Email\" \\\n\
                     --add-mx \"value=mail.acme.com,priority=10\" \\\n\
                     --add-txt \"data=v=spf1 include:_spf.acme.com ~all\"\n\
                 \n\
                 Next, check the file with `gddy domain-connect template validate`.\n\
                 \n\
                 AI assistants: use --non-interactive; the prompts need a terminal. Ask the \
                 user for the provider and service details instead of inventing them. Run \
                 `gddy guide domain-connect` and read \"Plan the template for your service\" \
                 before you ask the user anything.",
            )
            .with_interactivity(InteractivityPolicy::DefaultOnTty)
            .with_system(SYSTEM)
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .no_auth(true)
            .with_output_schema::<InitOutput>()
            .with_view(view_columns()),
        run,
    )
}

#[cfg(test)]
#[path = "init_tests.rs"]
mod tests;
