//! `gddy domain renewal quote` — price a renewal, lock a quote, cache it.

use cli_engine::{
    Alignment, CommandResult, CommandSpec, NextAction, NextActionParam, RuntimeCommandSpec,
    TableColumn, Tier,
};
use serde_json::json;

use domains_client::types;

use super::cache::{self, CachedRenewalQuote};
use super::errors::renewal_error;
use crate::domain::AGENT_RENEWAL_CONFIRMATION_INSTRUCTIONS;
use crate::domain::common::{format_money, make_client, period_label, validate_domain_name};
use crate::error::GddyError;
use crate::idn::DomainFormArgs;
use crate::next_action::next_action;
use crate::output_schema::output_schema;
use crate::scopes::DOMAINS_READ;

output_schema!(DomainRenewalQuoteResult {
    "domain": "string";
    "period": "number";
    "periodLabel": "string";
    "price": "string", optional;
    "currency": "string", optional;
    "currentExpiresAt": "string", optional;
    "newExpiresAt": "string", optional;
    "quoteToken": "string";
    "expiresAt": "string", optional;
    "irreversible": "bool", optional;
});

#[derive(Debug, Clone, clap::Args)]
struct QuoteArgs {
    /// Domain to renew (must be in your account), like example.com.
    #[arg(value_name = "DOMAIN")]
    domain: String,

    /// Renewal length in years (1-10), like 2.
    #[arg(long, value_name = "YEARS", value_parser = clap::value_parser!(u64).range(1..=10), default_value = "1")]
    period: u64,

    #[command(flatten)]
    domain_format: DomainFormArgs,
}

/// The follow-up a quote points at: renewing with the cached token. The agent
/// note is only for `--output json` readers; a person at their own terminal
/// doesn't need to be told to confirm with themselves.
///
/// Deliberately omits `--confirm`, so an assistant that runs the suggested
/// command verbatim reaches the confirmation gate instead of a charge.
fn purchase_next_action(quote_token: String, show_agent_note: bool) -> NextAction {
    let description = if show_agent_note {
        format!(
            "Renew at the quoted price (plus applicable taxes and fees) within \
            ~10 minutes. Requires --confirm. {AGENT_RENEWAL_CONFIRMATION_INSTRUCTIONS}"
        )
    } else {
        "Renew at the quoted price (plus applicable taxes and fees) within ~10 \
        minutes. Requires --confirm."
            .to_owned()
    };
    next_action(
        "domain renewal purchase --quote-token <quote-token>",
        description,
    )
    .with_param("quote-token", NextActionParam::value(quote_token))
}

/// The quote as output. Optional values are left out when the API sent none,
/// never written as JSON null.
fn quote_to_json(
    quote: &types::RenewalQuote,
    request_domain: &str,
    period: u64,
    token: &str,
) -> serde_json::Value {
    let mut out = json!({
        "domain": quote.domain.clone().unwrap_or_else(|| request_domain.to_owned()),
        "period": period,
        "periodLabel": period_label(period),
        "quoteToken": token,
    });
    if let Some(price) = quote.price.as_ref()
        && let Some(formatted) = format_money(price)
    {
        out["price"] = json!(formatted);
        if let Some(code) = price.currency_code.as_ref() {
            out["currency"] = json!(code.to_string());
        }
    }
    if let Some(at) = quote.current_expires_at.as_ref() {
        out["currentExpiresAt"] = json!(at.to_string());
    }
    if let Some(at) = quote.resolved_new_expires_at.as_ref() {
        out["newExpiresAt"] = json!(at.to_string());
    }
    if let Some(at) = quote.expires_at.as_ref() {
        out["expiresAt"] = json!(at.to_string());
    }
    if let Some(irreversible) = quote.irreversible {
        out["irreversible"] = json!(irreversible);
    }
    out
}

fn view_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("domain", "Domain"),
        TableColumn::new("price", "Price (before taxes and fees)").align(Alignment::Right),
        TableColumn::new("currency", "Currency"),
        TableColumn::new("periodLabel", "Period"),
        TableColumn::new("currentExpiresAt", "Expires Now"),
        TableColumn::new("newExpiresAt", "Expires After Renewal"),
        TableColumn::new("quoteToken", "Quote Token").no_truncate(true),
        TableColumn::new("expiresAt", "Quote Expires At"),
        TableColumn::new("irreversible", "Irreversible"),
    ]
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<QuoteArgs, _, _, _>(
        CommandSpec::from_args::<QuoteArgs>(
            "quote",
            "Price a domain renewal and lock a quote",
        )
        .with_long(
            "Quote the renewal of a domain you own: returns the renewal price, \
            the domain's current and new expiry dates, and a single-use quote \
            token (valid ~10 minutes). Quoting is free and changes nothing.\n\
            \n\
            The price includes any add-ons that renew with the domain, like \
            privacy protection. To leave an add-on out, cancel it in your \
            GoDaddy account before you quote. The price excludes taxes and \
            fees, like the ICANN fee, which are added when you renew, so the \
            total charged will be higher. After renewing, `gddy shopping order \
            get <order-id>` shows the total charged.\n\
            \n\
            Next, run `gddy domain renewal purchase` with the quote token. Go \
            to `gddy guide domain-renewal` for the full walkthrough.",
        )
        .with_system("domain")
        .with_tier(Tier::Read)
        .with_default_fields(
            "domain,price,currency,periodLabel,currentExpiresAt,newExpiresAt,quoteToken,expiresAt",
        )
        .with_output_schema::<DomainRenewalQuoteResult>()
        .with_view(view_columns())
        .with_scopes(&[DOMAINS_READ]),
        |ctx, args: QuoteArgs| async move {
            let domain = validate_domain_name(&args.domain)?;
            let period = args.period;
            let debug = !ctx.middleware.debug.is_empty();
            let period_nz =
                std::num::NonZeroU64::new(period).expect("clap value_parser enforces period >= 1");

            // Resolve auth first, so a missing login fails before anything else.
            let client = make_client(&ctx).await?;
            // Resolve the display form before a quote is requested and saved,
            // so a bad preference can't discard a token that was just issued.
            let domain_format = args.domain_format.form(&ctx)?;

            let quote = match client
                .quote_renewal()
                .body(types::QuoteRenewalBody {
                    domain: domain.clone(),
                    period: period_nz,
                })
                .send()
                .await
            {
                Ok(r) => r.into_inner(),
                Err(e) => return Err(renewal_error("quoting renewal", &domain, debug, e).await),
            };

            // A quote without a token can't be renewed from, so it isn't a quote.
            let Some(token) = quote.quote_token.as_ref().map(|t| t.to_string()) else {
                return Err(GddyError::unexpected(format!(
                    "the renewal quote for {domain} came back without a quote token, so it can't \
                     be used to renew."
                ))
                .into_cli_error());
            };

            let mut view = quote_to_json(&quote, &domain, period, &token);
            let quoted_domain = quote.domain.clone().unwrap_or_else(|| domain.clone());
            let field = |name: &str| view.get(name).and_then(|v| v.as_str()).map(str::to_owned);
            let cached = CachedRenewalQuote {
                domain: quoted_domain,
                period: quote.period.map_or(period, |p| p.get()),
                price: field("price"),
                currency: field("currency"),
                current_expires_at: field("currentExpiresAt"),
                new_expires_at: field("newExpiresAt"),
                expires_at: field("expiresAt"),
                // Minted now so every `purchase` attempt for this token reuses
                // it: a retry after a lost response can't renew twice.
                idempotency_key: uuid::Uuid::new_v4().to_string(),
            };
            // `purchase` can only rebuild the request from this local copy, so a
            // quote that can't be saved can't be used: fail instead of pointing
            // at a next step that would hit "no saved quote".
            cache::save(&token, cached).map_err(GddyError::into_cli_error)?;

            domain_format.convert_fields(&mut view, &["domain"]);
            Ok(CommandResult::new(view).with_next_actions(vec![purchase_next_action(
                token,
                ctx.middleware.output_format != "human",
            )]))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api_quote() -> types::RenewalQuote {
        serde_json::from_value(json!({
            "domain": "example.com",
            "period": 2,
            "price": {"currencyCode": "USD", "value": 4598},
            "currentExpiresAt": "2027-03-15T00:00:00Z",
            "resolvedNewExpiresAt": "2029-03-15T00:00:00Z",
            "quoteToken": "7f3a2b1c-9d8e-4012-a5b6-c1d2e3f4a5b6",
            "expiresAt": "2026-09-01T14:10:00Z",
            "irreversible": true
        }))
        .expect("quote")
    }

    #[test]
    fn quote_view_carries_the_price_dates_and_token() {
        let view = quote_to_json(&api_quote(), "example.com", 2, "tok");
        assert_eq!(view["domain"], "example.com");
        assert_eq!(view["price"], "45.98");
        assert_eq!(view["currency"], "USD");
        assert_eq!(view["periodLabel"], "2 years");
        assert_eq!(view["currentExpiresAt"], "2027-03-15T00:00:00Z");
        assert_eq!(view["newExpiresAt"], "2029-03-15T00:00:00Z");
        assert_eq!(view["quoteToken"], "tok");
        assert_eq!(view["irreversible"], true);
    }

    #[test]
    fn a_sparse_quote_omits_values_instead_of_writing_null() {
        let quote: types::RenewalQuote = serde_json::from_value(json!({})).expect("quote");
        let view = quote_to_json(&quote, "example.com", 1, "tok");
        for absent in [
            "price",
            "currency",
            "currentExpiresAt",
            "newExpiresAt",
            "expiresAt",
        ] {
            assert!(view.get(absent).is_none(), "{absent} should be absent");
        }
        assert_eq!(view["domain"], "example.com");
    }

    #[test]
    fn next_action_never_carries_the_confirmation_flag() {
        for show_agent_note in [false, true] {
            let action = purchase_next_action("tok".to_owned(), show_agent_note);
            assert!(!action.command.contains("--confirm"), "{}", action.command);
            assert!(
                action.description.contains("--confirm"),
                "the description says the flag is required"
            );
            assert_eq!(
                action.description.contains("AI assistants:"),
                show_agent_note,
                "the agent note appears only for non-human output"
            );
        }
    }
}
