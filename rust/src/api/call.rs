//! `api call` — makes an authenticated HTTP request against any endpoint in
//! the embedded catalog (or an unmatched path, falling back to the generic
//! gateway host).

use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use super::call_body::build_request_body;
use super::call_params::{append_query, partition_call_params, validate_required_params};
use super::catalog::{
    catalog, graphql_operation_redirect_error, locate_by_path, resolve_graphql_operation,
    resolve_operation,
};
use super::execution::ExecutionRoutes;
use super::http::{
    encode_path_segment, is_mutating_method, merge_required_scopes, parsed_extra_headers,
    send_and_report,
};

#[derive(Debug, Clone, clap::Args)]
struct CallArgs {
    /// Operation ID (like updateNameservers) or request path (like /v1/domains/example.com).
    #[arg(value_name = "ENDPOINT")]
    endpoint: String,

    /// HTTP method for a path (default GET). An operation ID already sets its own.
    #[arg(long, short = 'X', value_name = "METHOD")]
    method: Option<reqwest::Method>,

    /// Request body as raw JSON string.
    #[arg(long, short = 'd', value_name = "JSON")]
    body: Option<String>,

    /// Add a field to the request body (key=value, repeatable).
    #[arg(long, short = 'f', value_name = "KEY=VALUE")]
    field: Vec<String>,

    /// Read request body from a JSON file.
    #[arg(long, short = 'F', value_name = "PATH")]
    file: Option<String>,

    /// Operation parameter (name=value, repeatable): path, query, header,
    /// or body value, routed by the resolved operation's declared
    /// parameter locations (unrecognized names become body fields, like
    /// --field).
    #[arg(long, value_name = "NAME=VALUE")]
    param: Vec<String>,

    /// Extra request headers.
    #[arg(long, short = 'H', value_name = "KEY:VALUE")]
    header: Vec<String>,

    /// Include response headers in output.
    #[arg(long)]
    include: bool,

    /// Additional required OAuth scopes, merged with the endpoint's.
    // One value per occurrence, repeatable (`--scope a --scope b`) — a `Vec`
    // field defaults to append-style, not `num_args(1..)`, so it can't
    // greedily consume the ENDPOINT positional either.
    #[arg(long, short = 's', value_name = "SCOPE")]
    scope: Vec<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CallArgs, _, _, _>(
        CommandSpec::from_args::<CallArgs>("call", "Make an authenticated API request")
            .with_long(
                "Executes an authenticated HTTP request against any GoDaddy API \
                endpoint. ENDPOINT may be a literal path (like \
                /v1/commerce/stores/{storeId}/orders) or an operation id (run \
                `api operation list --domain <domain>` or `api search` to find \
                it). An operation id already fixes the path and HTTP method, so \
                omit `--method` (`HEAD` is also accepted for a GET operation); for a path, `--method` defaults to GET. After \
                the endpoint is located, `--param name=value` (repeatable) \
                supplies its path, query, header, and body values, routed based \
                on declared parameters; `api operation get <operation-id>` shows \
                which names are required. A value already present in a literal \
                path (a filled-in placeholder, or an existing ?name=value) \
                counts as already supplied. Supply the request body as raw JSON \
                (`--body '{...}'`), as individual fields (`--field key=value`, \
                repeatable), or from a JSON file (`--file body.json`). \
                `--field` and `--param` body values are added to a `--body` or \
                `--file` body, which must be a JSON object. Use the global \
                `--expr`/`--filter` flags (JMESPath) to extract or filter \
                response data, and `--include` to see response headers alongside \
                the body.",
            )
            .with_system("api")
            .with_tier(Tier::Mutate)
            .handles_dry_run(true)
            // The dry-run-for-mutating-methods branch never needs a token, so
            // resolution is deferred to the handler (which only calls
            // `credential_with_scopes` on the path that actually sends a
            // request) instead of the engine resolving eagerly beforehand.
            .auth_optional(),
        |ctx, args: CallArgs| async move {
            let endpoint = args.endpoint.as_str();
            // Locate the (Domain, Endpoint) match, if any — a literal path
            // via the exact/template `locate_by_path`, or a bare operation id
            // via `resolve_operation`.
            let (matched, mut path, parsed_method) = if endpoint.starts_with('/') {
                let method = args.method.clone().unwrap_or(reqwest::Method::GET);
                // Catalog paths never carry a query string — strip one off
                // before matching so a literal path like `/v1/foo?limit=10`
                // still resolves, while `path` (used for the request URL and
                // for `existing_query_param_names`) keeps it.
                let path_only = endpoint.split_once('?').map_or(endpoint, |(p, _)| p);
                (
                    locate_by_path(catalog(), path_only, method.as_str())?,
                    endpoint.to_owned(),
                    method,
                )
            } else {
                if resolve_graphql_operation(catalog(), endpoint).is_some() {
                    return Err(graphql_operation_redirect_error(endpoint, "graphql call"));
                }
                let (domain, ep) = resolve_operation(catalog(), endpoint, None)?;
                // An operation ID fixes both the path and the method, so
                // `--method` is optional; a conflicting one is a mistake. HEAD
                // is the one exception: it is GET without a body, so it's
                // accepted for a GET operation.
                let declared = ep.method.parse::<reqwest::Method>().map_err(|_| {
                    crate::error::GddyError::validation(format!(
                        "{} declares an invalid HTTP method: {}",
                        ep.operation_id, ep.method
                    ))
                    .into_cli_error()
                })?;
                let method = match args.method.clone() {
                    None => declared,
                    Some(explicit) if explicit.as_str().eq_ignore_ascii_case(declared.as_str()) => {
                        declared
                    }
                    Some(explicit)
                        if explicit == reqwest::Method::HEAD && declared == reqwest::Method::GET =>
                    {
                        explicit
                    }
                    Some(explicit) => {
                        return Err(crate::error::GddyError::validation(format!(
                            "{} uses {}, not {}",
                            ep.operation_id,
                            ep.method,
                            explicit.as_str()
                        ))
                        .with_fix(format!(
                            "Drop --method: gddy api call {} --param <name>=<value>",
                            ep.operation_id
                        ))
                        .into_cli_error());
                    }
                };
                (Some((domain, ep)), ep.path.clone(), method)
            };
            let method = parsed_method.as_str();
            let ep_opt = matched.map(|(_, ep)| ep);

            // Process: partition `--param` by the matched endpoint's declared
            // parameter locations (unmatched -> body, same as --field),
            // substitute path params, and validate every declared-required
            // parameter is satisfied — by `--param`, by `--header`, or already
            // present literally in ENDPOINT. Unconditional, including under
            // `--dry-run` (same rationale as the method check above): a bad
            // `--param`/`--header` or an unresolvable/ambiguous locate must
            // fail even in a dry run, not return a fake preview.
            let parts = partition_call_params(ep_opt, &args.param)?;
            for (name, value) in &parts.path {
                path = path.replace(&format!("{{{name}}}"), &encode_path_segment(value));
            }
            let mut extra_headers = parsed_extra_headers(&args.header)?;
            extra_headers.extend(parts.header.iter().cloned());
            if let Some(ep) = ep_opt {
                validate_required_params(ep, &path, &parts, &extra_headers)?;
            }

            // Build the body (`--file` > `--body`, with `--field`/`--param`
            // merged on top) before the dry-run short-circuit, for the same
            // reason: an unreadable file, malformed JSON, or fields that can't
            // merge into the body must fail in a dry run too.
            let request_body = build_request_body(
                args.file.as_deref(),
                args.body.as_deref(),
                &args.field,
                &parts.body,
            )?;

            // `--dry-run` is statically tagged `Tier::Mutate` since the method
            // is only known at runtime, but a GET/HEAD is safe to actually run
            // (and more useful previewed as real data than as a generic
            // string) — only short-circuit for methods that would mutate.
            if ctx.dry_run() && is_mutating_method(method) {
                return Ok(CommandResult::new(json!({
                    "command": "api:call",
                    "action": "dry-run: would execute",
                    "method": method,
                    "endpoint": endpoint,
                    "path": path,
                }))
                .with_dry_run());
            }

            // Required scopes = explicit --scope flags, plus the matched
            // endpoint's declared scopes. These drive OAuth scope step-up at
            // credential time.
            let flag_scopes = args.scope.clone();
            let endpoint_scopes = matched.map(|(_, ep)| ep.scopes.as_slice()).unwrap_or(&[]);
            let required = merge_required_scopes(flag_scopes, endpoint_scopes);

            let token = ctx.credential_with_scopes(&required).await?.token;
            let base_url = match matched {
                Some((domain, _)) => crate::environments::resolve_catalog_base_url(
                    &domain.name,
                    &domain.base_url,
                    &ctx.middleware.env,
                ),
                None => crate::http::api_url_for_env(&ctx.middleware.env)?,
            };
            let url = format!("{base_url}{path}");
            let url = append_query(&url, &parts.query)?;

            // GraphQL endpoints return HTTP 200 even on failure, carrying the error
            // in a top-level `errors` array. Detect the GraphQL commerce surfaces by
            // path and surface those errors instead of reporting a false success.
            let is_graphql = path.contains("graphql") || path.contains("subgraph");

            let execution_routes =
                ExecutionRoutes::for_environment(&ctx.middleware.env, &parsed_method, matched);

            send_and_report(
                parsed_method.clone(),
                method,
                &url,
                &token,
                &extra_headers,
                request_body,
                args.include,
                is_graphql,
                &required,
                endpoint,
                execution_routes,
                &ctx.middleware.output_format,
            )
            .await
        },
    )
}

#[cfg(test)]
mod tests {
    use cli_engine::{Cli, CliConfig};

    /// `call` opted into handler-driven `--dry-run` so a GET/HEAD can execute
    /// for real under `--dry-run` — but it still requires `Required` auth
    /// (no `.no_auth()`), so it must stay fail-closed regardless of method.
    #[tokio::test]
    async fn call_dry_run_get_still_requires_auth() {
        const AUTH_FAILURE_EXIT: i32 = 2;
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_default_auth_provider("godaddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "/v1/example",
                "--method",
                "GET",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(
            output.exit_code, AUTH_FAILURE_EXIT,
            "a GET falls through to the real request even under --dry-run, so it still needs \
             auth, got: {}",
            output.rendered
        );
    }

    /// `call` is `auth_optional()` specifically so the dry-run-for-mutating-
    /// methods branch never triggers credential resolution (previously it did,
    /// via the engine's `Required`-auth eager resolution before the handler
    /// even ran) — a POST preview must succeed with no auth provider at all.
    #[tokio::test]
    async fn call_dry_run_mutating_method_needs_no_auth() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "/v1/example",
                "--method",
                "POST",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let rendered: serde_json::Value =
            serde_json::from_str(&output.rendered).expect("valid json");
        assert_eq!(rendered["data"]["action"], "dry-run: would execute");
    }

    /// A malformed method must still be rejected under `--dry-run`, matching
    /// what the real path's `method.parse()` would do — a garbage method
    /// must not previously have returned a fake "would execute" success.
    #[tokio::test]
    async fn call_dry_run_rejects_a_malformed_method() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "/v1/example",
                "--method",
                "POST ",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        assert!(
            output.rendered.contains("invalid HTTP method"),
            "{}",
            output.rendered
        );
    }

    /// `--field` can't be merged into a non-object `--body`; that must fail
    /// under `--dry-run` as it would for real, not preview a request that
    /// silently drops the field. Malformed `--body` JSON fails the same way.
    #[tokio::test]
    async fn call_dry_run_rejects_fields_on_a_non_object_body_and_bad_json() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        for (body, expected) in [
            ("[1,2]", "JSON object body"),
            ("null", "JSON object body"),
            ("{not json", "invalid JSON body"),
        ] {
            let output = cli
                .run([
                    "gddy",
                    "api",
                    "call",
                    "/v1/example",
                    "--method",
                    "POST",
                    "--body",
                    body,
                    "--field",
                    "a=1",
                    "--dry-run",
                    "--output",
                    "json",
                ])
                .await;
            assert_ne!(output.exit_code, 0, "{body}: {}", output.rendered);
            assert!(
                output.rendered.contains(expected),
                "{body}: {}",
                output.rendered
            );
        }
    }

    /// A bare operation id with no catalog match must be rejected with a
    /// clear not-found error from `resolve_operation`, not silently built
    /// into an invalid request URL.
    #[tokio::test]
    async fn call_rejects_an_unresolvable_operation_id() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "totallyMadeUpOperationId",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        assert!(
            output.rendered.contains("no operation found matching"),
            "{}",
            output.rendered
        );
    }

    /// A bare operation id resolves via `resolve_operation`, substituting
    /// its declared path and header parameters from `--param` — exercised via
    /// a mutating method so it's safe to run under `--dry-run` without a
    /// token, and the preview reports the resolved concrete path.
    #[tokio::test]
    async fn call_dry_run_resolves_operation_id_and_substitutes_params() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "updateNameservers",
                "--param",
                "domain-name=example.com",
                "--param",
                "Idempotency-Key=11111111-1111-1111-1111-111111111111",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let rendered: serde_json::Value =
            serde_json::from_str(&output.rendered).expect("valid json");
        assert_eq!(
            rendered["data"]["path"], "/domain-names/example.com/nameservers",
            "{}",
            output.rendered
        );
    }

    /// The method comes from the operation, so a mutating operation called by
    /// ID with no `--method` still short-circuits under `--dry-run` instead of
    /// being sent as a GET.
    #[tokio::test]
    async fn call_by_operation_id_takes_its_method_from_the_operation() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "updateNameservers",
                "--param",
                "domain-name=example.com",
                "--param",
                "Idempotency-Key=11111111-1111-1111-1111-111111111111",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let rendered: serde_json::Value =
            serde_json::from_str(&output.rendered).expect("valid json");
        assert_eq!(rendered["data"]["method"], "PUT", "{}", output.rendered);
        assert_eq!(rendered["data"]["action"], "dry-run: would execute");
    }

    /// A `--method` that matches the operation is accepted, in any case.
    #[tokio::test]
    async fn call_by_operation_id_accepts_a_matching_method() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "updateNameservers",
                "--method",
                "put",
                "--param",
                "domain-name=example.com",
                "--param",
                "Idempotency-Key=11111111-1111-1111-1111-111111111111",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
    }

    /// HEAD is GET without a body, so it's accepted for a GET operation. It
    /// passes the method check and falls through to the real request, which
    /// needs auth, instead of being rejected as a conflicting method.
    #[tokio::test]
    async fn call_by_operation_id_accepts_head_for_a_get_operation() {
        const AUTH_FAILURE_EXIT: i32 = 2;
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_default_auth_provider("godaddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "getChannels",
                "--method",
                "HEAD",
                "--param",
                "storeId=11111111-1111-1111-1111-111111111111",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(
            output.exit_code, AUTH_FAILURE_EXIT,
            "expected the auth failure, not a method conflict: {}",
            output.rendered
        );
        assert!(!output.rendered.contains("not HEAD"), "{}", output.rendered);
    }

    /// HEAD is only the GET exception: it's still rejected for an operation
    /// that isn't a GET.
    #[tokio::test]
    async fn call_by_operation_id_rejects_head_for_a_non_get_operation() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "updateNameservers",
                "--method",
                "HEAD",
                "--param",
                "domain-name=example.com",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        assert!(
            output.rendered.contains("uses PUT, not HEAD"),
            "{}",
            output.rendered
        );
    }

    /// A `--method` that contradicts the operation is rejected rather than
    /// silently overridden, with a fix that drops the flag.
    #[tokio::test]
    async fn call_by_operation_id_rejects_a_conflicting_method() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "updateNameservers",
                "--method",
                "GET",
                "--param",
                "domain-name=example.com",
                "--param",
                "Idempotency-Key=11111111-1111-1111-1111-111111111111",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        assert!(
            output.rendered.contains("uses PUT, not GET"),
            "{}",
            output.rendered
        );
        assert!(
            output.rendered.contains("Drop --method"),
            "{}",
            output.rendered
        );
    }

    /// `--param` values routed to the path or a header don't touch the body, so
    /// they stay valid alongside a non-object `--body`; only `--field` and
    /// body-bound `--param` values need an object.
    #[tokio::test]
    async fn call_dry_run_allows_non_body_params_with_a_non_object_body() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "updateNameservers",
                "--method",
                "PUT",
                "--body",
                "[\"ns1.example.com\"]",
                "--param",
                "domain-name=example.com",
                "--param",
                "Idempotency-Key=11111111-1111-1111-1111-111111111111",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
    }

    /// Missing a required `--param` for a resolved operation id (here a
    /// required header, not a path param) is a validation error naming it,
    /// not a live request attempt.
    #[tokio::test]
    async fn call_rejects_a_resolved_operation_missing_a_required_param() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "updateNameservers",
                "--method",
                "PUT",
                "--param",
                "domain-name=example.com",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        assert!(
            output
                .rendered
                .contains("missing required --param value(s)"),
            "{}",
            output.rendered
        );
        assert!(
            output.rendered.contains("Idempotency-Key"),
            "{}",
            output.rendered
        );
    }

    /// A literal path processes identically to the same operation located
    /// by id: it resolves via `locate_by_path`, the header `--param` routes
    /// the same way, and the preview reports the same resolved `path` —
    /// except the path parameter needs no `--param` at all, since the literal
    /// path already has it filled in.
    #[tokio::test]
    async fn call_dry_run_literal_path_processes_the_same_as_operation_id() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "/domain-names/example.com/nameservers",
                "--method",
                "PUT",
                "--param",
                "Idempotency-Key=11111111-1111-1111-1111-111111111111",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let rendered: serde_json::Value =
            serde_json::from_str(&output.rendered).expect("valid json");
        assert_eq!(
            rendered["data"]["path"], "/domain-names/example.com/nameservers",
            "{}",
            output.rendered
        );
    }

    /// A literal path with its own `?...` query string still resolves via
    /// `locate_by_path` (which strips it before matching against templated
    /// catalog paths) — an unmatched fallback would silently skip
    /// required-value validation, so this exercises the regression by
    /// confirming a still-missing required header is still caught.
    #[tokio::test]
    async fn call_dry_run_literal_path_with_query_string_still_resolves() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "/domain-names/example.com/nameservers?foo=bar",
                "--method",
                "PUT",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        assert!(
            output
                .rendered
                .contains("missing required --param value(s)"),
            "{}",
            output.rendered
        );
        assert!(
            output.rendered.contains("Idempotency-Key"),
            "{}",
            output.rendered
        );
    }

    /// An unmatched literal path has no schema to route `--param` against, so
    /// every value falls through to the body — same permissiveness as
    /// `--field`, and the same thing that happens for an unrecognized
    /// `--param` name on a matched endpoint.
    #[tokio::test]
    async fn call_dry_run_unmatched_literal_path_param_falls_through_to_body() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_module(crate::api::module()),
        );
        let output = cli
            .run([
                "gddy",
                "api",
                "call",
                "/v1/totally/unmatched/path",
                "--method",
                "POST",
                "--param",
                "note=hello",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
    }
}
