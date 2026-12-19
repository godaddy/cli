//! `gddy domain renewal purchase` — renew a domain by accepting a cached quote.

use cli_engine::{CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, Tier};
use serde_json::json;

use domains_client::types;

use super::cache::{self, CachedRenewalQuote};
use super::errors::renewal_error;
use crate::domain::AGENT_RENEWAL_CONFIRMATION_INSTRUCTIONS;
use crate::domain::common::{
    format_operation_error, is_terminal_status, make_client_with_cred, order_next_action,
};
use crate::domain::polling::{OperationProgress, poll_operation};
use crate::domain::purchase::iso_datetime;
use crate::domain::quote_cache::Lookup;
use crate::error::{GddyError, codes};
use crate::idn::DomainFormArgs;
use crate::next_action::next_action;
use crate::output_schema::output_schema;
use crate::scopes::{DOMAINS_DOMAIN_UPDATE, DOMAINS_READ};

output_schema!(DomainRenewalPurchaseResult {
    // Present only in a `--dry-run` preview: what the real run would do.
    "action": "string", optional;
    "domain": "string";
    "period": "number";
    // Absent in a `--dry-run` preview, which sends nothing.
    "status": "string", optional;
    "operationId": "string", optional;
    // The order that holds the total actually charged (tax and fees included).
    // Absent while the renewal is still in progress.
    "orderId": "string", optional;
    // The domain's new expiry. Present once the renewal completes.
    "expiresAt": "string", optional;
    // The quoted price from `domain renewal quote`, not the amount charged.
    "price": "string", optional;
    "currency": "string", optional;
    "note": "string", optional;
});

/// Printed beside `price`, which is the quote's renewal price echoed back: the
/// renewal record carries no total, so the charge itself is only on the order.
const QUOTED_PRICE_NOTE: &str = "\
    price is the quoted renewal price. Taxes and fees like the ICANN fee are \
    added to it, so the total charged is higher; see the order for the total.";

/// Build the result payload. Optional fields appear only when present, never as
/// JSON null. `note` accompanies `price` so the quote's price isn't read as the
/// amount charged.
fn purchase_result(
    domain: &str,
    progress: &OperationProgress,
    operation_id: Option<String>,
    quote: &CachedRenewalQuote,
) -> serde_json::Value {
    let mut result = json!({
        "domain": domain,
        "period": quote.period,
        "status": progress.status,
    });
    if let Some(op) = operation_id {
        result["operationId"] = json!(op);
    }
    if let Some(id) = progress.order_id.as_deref() {
        result["orderId"] = json!(id);
    }
    if let Some(at) = progress.expires_at.as_deref() {
        result["expiresAt"] = json!(at);
    }
    if let Some(price) = quote.price.as_deref() {
        result["price"] = json!(price);
        result["note"] = json!(QUOTED_PRICE_NOTE);
    }
    if let Some(currency) = quote.currency.as_deref() {
        result["currency"] = json!(currency);
    }
    result
}

/// What `--dry-run` shows: the renewal the saved quote would submit, with the
/// same fields the real run reports (minus what only a submitted renewal has).
fn dry_run_preview(domain: &str, quote: &CachedRenewalQuote) -> serde_json::Value {
    let mut preview = json!({
        "action": "dry-run: would renew",
        "domain": domain,
        "period": quote.period,
    });
    if let Some(price) = quote.price.as_deref() {
        preview["price"] = json!(price);
        preview["note"] = json!(QUOTED_PRICE_NOTE);
    }
    if let Some(currency) = quote.currency.as_deref() {
        preview["currency"] = json!(currency);
    }
    preview
}

/// The request that renews `quote`: its domain and period restated next to the
/// quote token (the server checks them against the quote), plus the time the
/// customer confirmed. Everything the server fills in is left unset.
pub(super) fn renewal_request(
    quote: &CachedRenewalQuote,
    quote_token: &str,
    period: std::num::NonZeroU64,
    now: chrono::DateTime<chrono::Utc>,
) -> types::Renewal {
    types::Renewal {
        consent: types::RenewalConsent {
            agreed_at: types::DateTime(iso_datetime(now)),
            // Server-derived from the request's auth context.
            agreed_by: None,
        },
        created_at: None,
        domain: quote.domain.clone(),
        expires_at: None,
        links: vec![],
        operation_id: None,
        order_id: None,
        period,
        price: None,
        quote_token: Some(types::Uuid(quote_token.to_owned())),
        renewal_id: None,
        status: None,
        updated_at: None,
    }
}

/// The charge gate: a renewal charges the account and can't be undone, so it
/// needs `--confirm`. Pure (no I/O) so the gating is unit-testable.
///
/// `show_agent_note` is `false` for `--output human`: a person at their own
/// terminal doesn't need to be told to confirm with themselves.
fn confirm_gate(
    quote: &CachedRenewalQuote,
    confirm: bool,
    show_agent_note: bool,
) -> Result<(), GddyError> {
    if confirm {
        return Ok(());
    }
    let CachedRenewalQuote { domain, period, .. } = quote;
    let agent_note = if show_agent_note {
        format!(" {AGENT_RENEWAL_CONFIRMATION_INSTRUCTIONS}")
    } else {
        String::new()
    };
    Err(GddyError::validation(format!(
        "renewing {domain} for {period} year(s) charges your account and can't \
        be undone. The quoted price doesn't include applicable taxes and fees, \
        so the total charged will be higher.{agent_note}"
    ))
    .with_fix("After you've reviewed the price, run it again with --confirm."))
}

/// Description for the `domain get` follow-up, matching whether the renewal
/// finished or polling gave up while it was still in progress.
fn next_action_description(status: &str) -> &'static str {
    if status == "COMPLETED" {
        "See the domain's new expiry date"
    } else {
        "Check whether the renewal has finished (it was still in progress after polling)"
    }
}

#[derive(Debug, Clone, clap::Args)]
struct PurchaseArgs {
    /// The quote token from `gddy domain renewal quote` (locks the price).
    #[arg(long = "quote-token", value_name = "TOKEN")]
    quote_token: String,

    /// Confirm the renewal; required because it charges your account.
    #[arg(long)]
    confirm: bool,

    #[command(flatten)]
    domain_format: DomainFormArgs,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<PurchaseArgs, _, _, _>(
        CommandSpec::from_args::<PurchaseArgs>(
            "purchase",
            "Renew a domain from a quote (paid; charges your account)",
        )
        .with_long(format!(
            "Renew a domain by accepting a quote from `gddy domain renewal quote`. \
            This charges your GoDaddy account and can't be undone, so it's gated \
            behind --confirm. The quoted price doesn't include taxes and fees \
            like the ICANN fee; those are added to the total charged. After the \
            renewal completes, `gddy shopping order get <order-id>` shows the \
            total.\n\
            \n\
            The quote token locks the price and the renewal length. The renewal \
            runs in the background, and `purchase` waits for it to finish. A \
            usable payment method must be on file. Add one with `gddy \
            payment-method add`.\n\
            \n\
            {AGENT_RENEWAL_CONFIRMATION_INSTRUCTIONS}\n\
            \n\
            Typical flow:\n  \
            1. gddy domain renewal quote example.com --period 2 # review the price\n  \
            2. gddy domain renewal purchase --quote-token <token> --confirm\n\
            \n\
            The quote is saved on this machine, so run both commands here within \
            the token's ~10-minute lifetime. Go to `gddy guide domain-renewal` \
            for the full walkthrough."
        ))
        .with_system("domain")
        .with_tier(Tier::Destructive)
        .mutates(true)
        .handles_dry_run(true)
        .with_output_schema::<DomainRenewalPurchaseResult>()
        .with_scopes(&[DOMAINS_READ, DOMAINS_DOMAIN_UPDATE]),
        |ctx, args: PurchaseArgs| async move {
            let quote_token = args.quote_token;
            let debug = !ctx.middleware.debug.is_empty();
            // Resolve the display form up front: a bad preference must fail
            // before the renewal is submitted, not after the charge.
            let domain_format = args.domain_format.form(&ctx)?;

            // Resolve auth before reading the saved quote, so a missing login
            // fails locally without spending the ~10-minute quote window.
            let cred = ctx.credential().await?;

            // Read-only: the quote is only removed once the renewal is
            // accepted, so a run that stops at the gate or fails to charge
            // leaves it reusable.
            let lookup = cache::get(&quote_token);
            if let Some(error) = cache::lookup_error(&lookup) {
                return Err(error.into_cli_error());
            }
            let Lookup::Found(cached) = lookup else {
                unreachable!("lookup_error returns None only for a found quote")
            };
            let cached = *cached;
            let domain = cached.domain.clone();

            confirm_gate(
                &cached,
                args.confirm,
                ctx.middleware.output_format != "human",
            )
            .map_err(GddyError::into_cli_error)?;

            let period_nz = std::num::NonZeroU64::new(cached.period).ok_or_else(|| {
                GddyError::validation(format!(
                    "the saved quote for {domain} has an invalid renewal length. Get a new quote."
                ))
                .with_fix(format!("Run: gddy domain renewal quote {domain}"))
                .into_cli_error()
            })?;

            // Built before the preview, so a client setting the real call
            // would reject (like a non-HTTPS API address) fails here too.
            // Building sends nothing.
            let client = make_client_with_cred(&ctx.middleware.env, &cred)?;

            if ctx.dry_run() {
                // Everything the real call needs has been read and checked above.
                let mut preview = dry_run_preview(&domain, &cached);
                domain_format.convert_fields(&mut preview, &["domain"]);
                return Ok(CommandResult::new(preview).with_dry_run());
            }

            let renewal = renewal_request(&cached, &quote_token, period_nz, chrono::Utc::now());

            let accepted = match client
                .renew_domain()
                .idempotency_key(cached.idempotency_key.clone())
                .body(renewal)
                .send()
                .await
            {
                Ok(r) => r.into_inner(),
                Err(e) => return Err(renewal_error("domain renewal", &domain, debug, e).await),
            };
            let operation_id = accepted.operation_id.clone();
            let mut progress = OperationProgress {
                status: accepted
                    .status
                    .as_ref()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "SUBMITTED".to_string()),
                order_id: accepted.order_id.clone(),
                expires_at: accepted.expires_at.as_ref().map(|e| e.to_string()),
                error: None,
            };
            if let Some(op_id) = operation_id.as_ref() {
                progress = poll_operation(&client, op_id, progress).await;
            }
            // The token is spent once the renewal reaches a final status, so
            // drop the saved copy too (single-use). Until then keep it: if this
            // run is interrupted while waiting, running the same command again
            // replays the accepted renewal (same idempotency key) instead of
            // sending anyone back to quote and pay a second time.
            if is_terminal_status(&progress.status) {
                cache::remove(&quote_token);
            }

            // A terminal FAILED status means nothing was renewed: report an
            // error (non-zero exit), not a success payload.
            if progress.status == "FAILED" {
                let op = operation_id
                    .as_ref()
                    .map_or_else(|| "unknown".to_owned(), |o| o.to_string());
                let detail = format_operation_error(progress.error.as_ref());
                return Err(GddyError::new(
                    codes::UNEXPECTED_ERROR,
                    format!(
                        "renewal for {domain} failed (operation {op}){detail}; the domain wasn't \
                         renewed."
                    ),
                )
                .with_fix(format!(
                    "Get a new quote and try again with: gddy domain renewal quote {domain}"
                ))
                .into_cli_error());
            }

            // Polling gave up before a terminal state. The renewal may still
            // finish, so say how to check rather than implying it did.
            let still_pending = !is_terminal_status(&progress.status);
            if let Some(op) = operation_id.as_ref().filter(|_| still_pending) {
                tracing::info!(
                    %domain,
                    status = %progress.status,
                    operation_id = %op,
                    "renewal still in progress after polling; check later with \
                     `gddy domain operation status {op}`"
                );
            }

            let mut result = purchase_result(
                &domain,
                &progress,
                operation_id.as_ref().map(|op| op.to_string()),
                &cached,
            );
            let mut actions = vec![
                next_action(
                    "domain get <domain>",
                    next_action_description(&progress.status),
                )
                .with_param(
                    "domain",
                    NextActionParam::value(domain_format.render(&domain)),
                ),
            ];
            if let Some(id) = progress.order_id.clone() {
                actions.push(order_next_action(id));
            }
            if let Some(op) = operation_id.as_ref().filter(|_| still_pending) {
                actions.push(
                    next_action(
                        "domain operation status <operation-id>",
                        "Check whether the renewal has finished since polling gave up",
                    )
                    .with_param("operation-id", NextActionParam::value(op.to_string())),
                );
            }
            domain_format.convert_fields(&mut result, &["domain"]);
            Ok(CommandResult::new(result).with_next_actions(actions))
        },
    )
}

#[cfg(test)]
mod tests {
    use cli_engine::{DetailedError as _, PipelineOpts, apply_pipeline};

    use super::*;

    fn quote() -> CachedRenewalQuote {
        CachedRenewalQuote {
            domain: "example.com".to_owned(),
            period: 2,
            price: Some("45.98".to_owned()),
            currency: Some("USD".to_owned()),
            current_expires_at: None,
            new_expires_at: None,
            expires_at: None,
            idempotency_key: "idem".to_owned(),
        }
    }

    fn progress(status: &str) -> OperationProgress {
        OperationProgress {
            status: status.to_owned(),
            order_id: None,
            expires_at: None,
            error: None,
        }
    }

    #[test]
    fn renewing_needs_confirm_and_names_what_will_be_charged() {
        let error = confirm_gate(&quote(), false, false).expect_err("gated without --confirm");
        assert_eq!(error.error_code(), "VALIDATION_ERROR");
        let message = error.to_string();
        assert!(message.contains("example.com"), "{message}");
        assert!(message.contains("2 year(s)"), "{message}");
        assert!(message.contains("taxes and fees"), "{message}");
        assert!(error.error_fix().expect("fix").contains("--confirm"));
        assert!(confirm_gate(&quote(), true, false).is_ok());
    }

    #[test]
    fn the_agent_note_appears_only_for_non_human_output() {
        let human = confirm_gate(&quote(), false, false).expect_err("gated");
        let agent = confirm_gate(&quote(), false, true).expect_err("gated");
        assert!(!human.to_string().contains("AI assistants:"));
        let agent = agent.to_string();
        assert!(agent.contains("AI assistants:"), "{agent}");
        assert!(agent.contains("explicit confirmation"), "{agent}");
    }

    #[test]
    fn result_pairs_the_quoted_price_with_a_note_and_omits_absent_values() {
        let pending = purchase_result("example.com", &progress("EXECUTING"), None, &quote());
        assert_eq!(pending["status"], "EXECUTING");
        assert_eq!(pending["price"], "45.98");
        assert!(
            pending["note"]
                .as_str()
                .is_some_and(|n| n.contains("total charged"))
        );
        for absent in ["operationId", "orderId", "expiresAt"] {
            assert!(pending.get(absent).is_none(), "{absent} should be absent");
        }

        let mut done = progress("COMPLETED");
        done.order_id = Some("order-1".to_owned());
        done.expires_at = Some("2029-03-15T00:00:00Z".to_owned());
        let done = purchase_result("example.com", &done, Some("op-1".to_owned()), &quote());
        assert_eq!(done["orderId"], "order-1");
        assert_eq!(done["expiresAt"], "2029-03-15T00:00:00Z");
        assert_eq!(done["operationId"], "op-1");
    }

    // With a default field list the engine would project every result, a
    // preview included, onto it: dropping the fields it lacks and printing blank
    // lines for the fields the result doesn't have. With none, a real run and a
    // preview each show exactly what they report. Runs the engine's own
    // projection, as an unprojected command gets it, on both outputs.
    #[test]
    fn a_real_run_and_a_preview_show_everything_they_report_and_nothing_else() {
        let mut done = progress("COMPLETED");
        done.order_id = Some("order-1".to_owned());
        done.expires_at = Some("2029-03-15T00:00:00Z".to_owned());
        let real = purchase_result("example.com", &done, Some("op-1".to_owned()), &quote());
        let preview = dry_run_preview("example.com", &quote());

        for (what, output) in [("real run", real), ("dry-run preview", preview)] {
            let emitted: Vec<String> = output
                .as_object()
                .expect("an object")
                .keys()
                .cloned()
                .collect();
            assert!(
                command().spec.default_fields.is_none(),
                "a default field list would add blank lines for the fields {what} lacks"
            );
            let mut projected = output.clone();
            apply_pipeline(&mut projected, &PipelineOpts::default())
                .expect("the projection applies");
            for field in &emitted {
                assert!(
                    projected.get(field).is_some(),
                    "{what}: {field} is reported but missing from the output: {projected}"
                );
            }
            assert_eq!(
                projected.as_object().map(|o| o.len()),
                Some(emitted.len()),
                "{what}: the output has fields the result doesn't report"
            );
        }
    }

    #[test]
    fn the_preview_says_what_would_happen_and_for_how_long() {
        let preview = dry_run_preview("example.com", &quote());
        assert_eq!(preview["action"], "dry-run: would renew");
        assert_eq!(preview["period"], 2);
        assert_eq!(preview["price"], "45.98");
        assert!(preview.get("status").is_none(), "nothing was submitted");
    }

    #[test]
    fn a_result_without_a_price_has_no_note() {
        let mut no_price = quote();
        no_price.price = None;
        let result = purchase_result("example.com", &progress("COMPLETED"), None, &no_price);
        assert!(result.get("price").is_none());
        assert!(result.get("note").is_none());
    }

    #[test]
    fn follow_up_wording_matches_whether_the_renewal_finished() {
        assert!(next_action_description("COMPLETED").contains("new expiry"));
        assert!(next_action_description("EXECUTING").contains("still in progress"));
    }
}
