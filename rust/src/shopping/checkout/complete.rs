use std::collections::BTreeMap;

use cli_engine::{CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, Tier};
use serde_json::{Map, Value};
use shopping_client::types::{
    CatalogLookupLookupRequest, CheckoutCompleteRequest, CheckoutCompleteRequestSchema,
    ComGodaddyShoppingCheckoutInputSchemaConsentAcceptance as ConsentAcceptance,
    ComGodaddyShoppingCheckoutInputSchemaConsentAcceptanceAgreementTypesItem as AgreementType,
    LookupCatalogResponse, LookupRequest, UcpRefsSchemaPayment,
};

use super::get::pending_order_action;
use super::review;
use crate::next_action::next_action;
use crate::shopping::AGENT_PURCHASE_CONFIRMATION_INSTRUCTIONS;
use crate::shopping::SHOPPING_PURCHASE_SCOPES;
use crate::shopping::client::{Checkout, ClientError};
use crate::shopping::common::{
    CheckoutInput, client_err, make_client, payment_selection_body, reject_response_errors,
    require_selected_payment_instrument, selected_payment_id, update_response,
};
use crate::shopping::human::{
    CHECKOUT_COMPLETE_VIEW_ID, checkout_completion_response, empty_acknowledgement_response,
};

#[derive(Debug, Clone, clap::Args)]
struct Args {
    /// Checkout session ID.
    #[arg(value_name = "CHECKOUT_ID")]
    id: String,

    /// Saved payment method ID to use when the checkout session has none selected. Omit to use the selected method.
    #[arg(long, value_name = "INSTRUMENT_ID")]
    payment_instrument: Option<String>,

    /// Accept every required agreement shown for the checkout session.
    #[arg(long)]
    agree: bool,

    /// Confirmation code that `shopping checkout get` shows. Places the order only if the checkout session still matches that review.
    #[arg(long, value_name = "CODE", value_parser = review::parse_code)]
    confirm: Option<String>,

    /// Billing address as a JSON object. Supported fields: first_name, last_name, phone_number, street_address, extended_address, address_locality, address_region, postal_code, address_country.
    #[arg(long, value_name = "JSON")]
    billing_address: Option<String>,
}

/// Points at the order once the API returns its ID; an accepted completion
/// without one is followed up through the checkout session, which links to the
/// order as soon as it exists and keeps suggesting a re-check until then.
fn order_follow_up_action(
    order_id: Option<String>,
    checkout_id: &str,
    show_agent_note: bool,
) -> cli_engine::NextAction {
    match order_id {
        Some(order_id) => next_action(
            "shopping order get <order-id> --wait",
            "Review the order after it becomes visible",
        )
        .with_param("order-id", NextActionParam::value(order_id)),
        None => pending_order_action(checkout_id.to_owned(), show_agent_note),
    }
}

fn completion_error(error: ClientError) -> cli_engine::CliCoreError {
    crate::error::GddyError::from(error).into_cli_error()
}

/// How long to wait for the optional follow-up suggestions after an order is
/// placed.
const PRODUCT_LOOKUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

async fn lookup_product_actions(
    client: &shopping_client::Client,
    product_ids: Vec<String>,
) -> cli_engine::Result<Vec<cli_engine::NextAction>> {
    let response = crate::shopping::client::decode::<LookupCatalogResponse>(
        client
            .lookup_catalog()
            .body(LookupRequest(CatalogLookupLookupRequest {
                ids: product_ids,
                ..Default::default()
            }))
            .send()
            .await,
    )
    .await
    .map_err(client_err)?;
    interpret_lookup_response(response)
}

fn interpret_lookup_response(
    response: Option<LookupCatalogResponse>,
) -> cli_engine::Result<Vec<cli_engine::NextAction>> {
    match response {
        Some(LookupCatalogResponse::LookupResponse(response)) => {
            reject_response_errors(&response.messages)?;
            Ok(crate::shopping::product_actions::post_purchase_actions(
                &response,
            ))
        }
        Some(LookupCatalogResponse::ErrorResponse(payload)) => Err(client_err(
            ClientError::UnexpectedErrorPayload(payload.into()),
        )),
        None => Ok(Vec::new()),
    }
}

fn selected_payment_body(checkout: &Checkout) -> cli_engine::Result<UcpRefsSchemaPayment> {
    let payment_instrument = selected_payment_id(checkout).ok_or_else(|| {
        crate::error::GddyError::validation("no payment method is selected for this checkout session")
            .with_fix(
                "Select one with `shopping checkout update <checkout-id> --payment-instrument <payment-instrument-id>`.",
            )
            .into_cli_error()
    })?;
    payment_selection_body(payment_instrument)
}

const BILLING_ADDRESS_FIELDS: &[&str] = &[
    "first_name",
    "last_name",
    "phone_number",
    "street_address",
    "extended_address",
    "address_locality",
    "address_region",
    "postal_code",
    "address_country",
];

fn billing_address(input: Option<&str>) -> cli_engine::Result<Option<Map<String, Value>>> {
    let Some(input) = input else {
        return Ok(None);
    };
    let address: Value = serde_json::from_str(input).map_err(|error| {
        crate::error::GddyError::validation(format!("invalid --billing-address JSON: {error}"))
            .into_cli_error()
    })?;
    let address = address.as_object().ok_or_else(|| {
        crate::error::GddyError::validation("--billing-address must be a JSON object")
            .into_cli_error()
    })?;
    if address.is_empty() {
        return Err(crate::error::GddyError::validation(
            "--billing-address must contain at least one address field",
        )
        .into_cli_error());
    }
    for (field, value) in address {
        if !BILLING_ADDRESS_FIELDS.contains(&field.as_str()) {
            return Err(crate::error::GddyError::validation(format!(
                "--billing-address does not support field {field:?}"
            ))
            .with_fix(format!("Use only: {}.", BILLING_ADDRESS_FIELDS.join(", ")))
            .into_cli_error());
        }
        if !value.is_string() || value.as_str().is_none_or(|value| value.trim().is_empty()) {
            return Err(crate::error::GddyError::validation(format!(
                "--billing-address field {field:?} must be a non-empty string"
            ))
            .into_cli_error());
        }
    }
    Ok(Some(address.clone()))
}

fn required_agreements(checkout: &Checkout) -> Vec<(&str, &str, Option<&str>)> {
    checkout
        .required_agreements
        .iter()
        .filter(|agreement| agreement.required == Some(true))
        .filter_map(|agreement| {
            let key = agreement.key.as_ref()?.as_str();
            if key.trim().is_empty() {
                return None;
            }
            let title = agreement
                .title
                .as_ref()
                .map(|title| title.as_str())
                .filter(|title| !title.trim().is_empty())
                .unwrap_or(key);
            Some((key, title, agreement.url.as_deref()))
        })
        .fold(BTreeMap::new(), |mut agreements, (key, title, url)| {
            agreements.entry(key).or_insert((title, url));
            agreements
        })
        .into_iter()
        .map(|(key, (title, url))| (key, title, url))
        .collect()
}

/// `show_agent_note` should be `false` for `--output human` — a human reading
/// their own terminal doesn't need to be told to show themselves the price
/// and confirm with themselves; the note is for an AI assistant consuming
/// `--output json` on the user's behalf.
fn agreement_gate(
    checkout: &Checkout,
    agree: bool,
    show_agent_note: bool,
) -> cli_engine::Result<()> {
    if agree {
        return Ok(());
    }
    let agreements = required_agreements(checkout);
    let details = agreements
        .iter()
        .map(|(key, title, url)| match url {
            Some(url) => format!("  - {title} ({key}): {url}"),
            None => format!("  - {title} ({key})"),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let message = if details.is_empty() {
        "placing an order requires acknowledging the checkout session's terms and important links"
            .to_owned()
    } else {
        format!("placing an order requires accepting these checkout session agreements:\n{details}")
    };
    let fix = if show_agent_note {
        format!(
            "Review the checkout session with `shopping checkout get <checkout-id>`, then re-run with --agree and --confirm <code>, using the confirmation code it shows. {AGENT_PURCHASE_CONFIRMATION_INSTRUCTIONS}"
        )
    } else {
        "Review the checkout session with `shopping checkout get <checkout-id>`, then re-run with --agree and --confirm <code>, using the confirmation code it shows.".to_owned()
    };
    Err(crate::error::GddyError::validation(message)
        .with_fix(fix)
        .into_cli_error())
}

/// An order can only be placed from a session that is ready for it. A session
/// that is already placed, or being placed, must never be placed again.
fn ready_gate(checkout: &Checkout) -> cli_engine::Result<()> {
    match checkout.status.as_deref() {
        Some(review::READY_STATUS) => Ok(()),
        Some("completed" | "complete_in_progress") => {
            Err(crate::error::GddyError::validation(
                "this checkout session has already been placed or is being placed",
            )
            .with_fix(
                "Check on it with `shopping checkout get <checkout-id>`. Do not place the order again.",
            )
            .into_cli_error())
        }
        status => Err(crate::error::GddyError::validation(format!(
            "this checkout session isn't ready to place an order (status: {})",
            status.unwrap_or("unknown")
        ))
        .with_fix(
            "Review it with `shopping checkout get <checkout-id>` and finish the steps it suggests, such as choosing a payment method.",
        )
        .into_cli_error()),
    }
}

/// The confirmation code covers the payment method selected on the session, so
/// `--payment-instrument` may only fill in a method when none is selected. A
/// different method would charge a card the customer never reviewed.
fn payment_instrument_gate(checkout: &Checkout, requested: Option<&str>) -> cli_engine::Result<()> {
    match (requested, selected_payment_id(checkout)) {
        (Some(requested), Some(selected)) if requested != selected => Err(
            crate::error::GddyError::validation(
                "--payment-instrument names a different payment method than the one selected for this checkout session",
            )
            .with_fix(
                "Select it with `shopping checkout update <checkout-id> --payment-instrument <payment-instrument-id>`, review the checkout session again, then place the order with its new confirmation code.",
            )
            .into_cli_error(),
        ),
        _ => Ok(()),
    }
}

/// Requires `--confirm` and checks it against the session as it is now, so the
/// order is only placed for the items, total, and agreements the customer
/// reviewed. `show_agent_note` is as for [`agreement_gate`].
fn confirmation_gate(
    checkout: &Value,
    confirm: Option<&str>,
    show_agent_note: bool,
) -> cli_engine::Result<()> {
    let agent_note = if show_agent_note {
        format!(" {AGENT_PURCHASE_CONFIRMATION_INSTRUCTIONS}")
    } else {
        String::new()
    };
    let summary = review::current_summary(checkout);
    let Some(current) = review::confirmation_code(checkout) else {
        return Err(crate::error::GddyError::validation(
            "this checkout session can't be confirmed because it has no total or currency yet",
        )
        .with_fix(format!(
            "Check it again with `shopping checkout get <checkout-id>`, and don't place the order until it shows a total and a confirmation code.{agent_note}"
        ))
        .into_cli_error());
    };
    let Some(confirm) = confirm else {
        return Err(crate::error::GddyError::validation(format!(
            "placing this order charges your account and can't be undone. {summary}"
        ))
        .with_fix(format!(
            "Review the checkout session with `shopping checkout get <checkout-id>`, then re-run with --confirm <code>, using the confirmation code it shows.{agent_note}"
        ))
        .into_cli_error());
    };
    if current == confirm {
        return Ok(());
    }
    Err(crate::error::GddyError::validation(format!(
        "the checkout session changed since it was reviewed, so the order wasn't placed. {summary}"
    ))
    .with_fix(format!(
        "Review the checkout session again with `shopping checkout get <checkout-id>`, then re-run with --confirm <code>, using the new confirmation code.{agent_note}"
    ))
    .into_cli_error())
}

fn completion_consent(checkout: &Checkout) -> Option<ConsentAcceptance> {
    let agreement_types = required_agreements(checkout)
        .into_iter()
        .map(|(key, _, _)| {
            AgreementType::try_from(key).expect("agreement keys were read from validated keys")
        })
        .collect::<Vec<_>>();
    if agreement_types.is_empty() {
        return None;
    }
    Some(ConsentAcceptance {
        agreement_types: Some(agreement_types),
        agreed_at: Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
    })
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<Args, _, _, _>(
        CommandSpec::from_args::<Args>("complete", "Place an order from a checkout session")
            .with_long(format!(
                "Place an order with the checkout session's selected saved \
                payment method. Use --payment-instrument only when the session has \
                no selected method; to change the selected method, run `shopping checkout \
                update` and review the session again. \
                Review its required agreements and important links first. The \
                --agree flag on checkout completion acknowledges and accepts all \
                required agreements; use it only after that review. The \
                --confirm flag takes the confirmation code that \
                `shopping checkout get` shows, and places the order only if the \
                checkout session still matches that review. If it changed, the \
                order isn't placed, and you review it again. \
                {AGENT_PURCHASE_CONFIRMATION_INSTRUCTIONS}",
            ))
            .with_system("shopping")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_scopes(SHOPPING_PURCHASE_SCOPES)
            .auth_optional()
            .with_view_id(CHECKOUT_COMPLETE_VIEW_ID),
        |ctx, args: Args| async move {
            let client = make_client(&ctx).await?;
            let checkout = crate::shopping::client::get_checkout(&client, &args.id)
                .await
                .map_err(client_err)?;
            reject_response_errors(&checkout.messages)?;
            ready_gate(&checkout)?;
            payment_instrument_gate(&checkout, args.payment_instrument.as_deref())?;
            let show_agent_note = ctx.middleware.output_format != "human";
            agreement_gate(&checkout, args.agree, show_agent_note)?;
            let reviewed = serde_json::to_value(&checkout).map_err(|error| {
                crate::error::GddyError::unexpected(format!(
                    "failed to encode checkout session: {error}"
                ))
                .into_cli_error()
            })?;
            confirmation_gate(&reviewed, args.confirm.as_deref(), show_agent_note)?;
            let billing_address = billing_address(args.billing_address.as_deref())?;
            let mut body = if let Some(payment_instrument) = args.payment_instrument {
                CheckoutInput {
                    payment_instrument: Some(payment_instrument),
                    ..CheckoutInput::default()
                }
                .completion_body()?
            } else {
                CheckoutCompleteRequest(CheckoutCompleteRequestSchema {
                    payment: Some(selected_payment_body(&checkout)?),
                    ..Default::default()
                })
            };
            if let Some(consent) = completion_consent(&checkout) {
                body.0.consent = Some(consent);
            }
            if let Some(billing_address) = billing_address
                && let Some(payment) = body.0.payment.as_mut()
                && let Some(instrument) = payment.0.instruments.first_mut()
            {
                instrument.billing_address = billing_address;
            }
            let instruments = body
                .0
                .payment
                .as_ref()
                .map_or(&[][..], |payment| payment.0.instruments.as_slice());
            require_selected_payment_instrument(instruments)?;
            let idempotency_key = uuid::Uuid::new_v4().to_string();
            if ctx.dry_run() {
                return Ok(CommandResult::new(serde_json::json!({
                    "action": "dry-run: would place order",
                    "id": args.id,
                    "body": serde_json::to_value(&body).map_err(|error| {
                        crate::error::GddyError::unexpected(format!(
                            "failed to encode checkout completion request: {error}"
                        ))
                        .into_cli_error()
                    })?,
                }))
                .with_dry_run());
            }

            let completion = crate::shopping::client::complete_checkout(
                &client,
                &args.id,
                body,
                &idempotency_key,
            )
            .await
            .map_err(completion_error)?
            .map(update_response)
            .transpose()?;
            // After the order is placed, so a slow lookup can't widen the gap
            // between checking the session and placing the order.
            let product_ids = crate::shopping::product_actions::purchased_product_ids(&checkout);
            let product_actions = if product_ids.is_empty() {
                Vec::new()
            } else {
                // Suggestions are optional, so a slow lookup is dropped rather
                // than holding back the order confirmation.
                match tokio::time::timeout(
                    PRODUCT_LOOKUP_TIMEOUT,
                    lookup_product_actions(&client, product_ids),
                )
                .await
                {
                    Ok(Ok(actions)) => actions,
                    Ok(Err(error)) => {
                        tracing::warn!(error = %error, "could not look up purchased product categories");
                        Vec::new()
                    }
                    Err(_) => {
                        tracing::warn!("timed out looking up purchased product categories");
                        Vec::new()
                    }
                }
            };
            let is_acknowledgement = completion.is_none();
            let order_id = completion
                .as_ref()
                .and_then(|completion| completion.order.as_ref())
                .and_then(|order| order.id.clone());
            let mut actions = vec![order_follow_up_action(
                order_id,
                &args.id,
                ctx.middleware.output_format != "human",
            )];
            actions.extend(product_actions);
            let completion = serde_json::to_value(&completion).map_err(|error| {
                crate::error::GddyError::unexpected(format!(
                    "failed to encode checkout completion response: {error}"
                ))
                .into_cli_error()
            })?;
            let output = if ctx.middleware.output_format == "human" {
                if is_acknowledgement {
                    empty_acknowledgement_response(
                        "The Shopping API accepted the request but hasn't returned completion details yet.",
                    )
                } else {
                    checkout_completion_response(&completion)
                }
            } else {
                completion
            };
            Ok(CommandResult::new(output).with_next_actions(actions))
        },
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shopping_client::types::{
        CatalogLookupLookupResponse, ErrorResponse, LookupResponse, Message, MessageError, Payment,
        PaymentInstrumentSelectedPaymentInstrument, RequiredAgreementSchema,
        RequiredAgreementSchemaKey, RequiredAgreementSchemaTitle,
    };

    use super::*;

    #[test]
    fn order_follow_up_prefers_the_order_and_falls_back_to_the_checkout() {
        let order = order_follow_up_action(Some("order-1".to_owned()), "checkout-1", true);
        assert_eq!(order.command, "gddy shopping order get <order-id> --wait");
        assert_eq!(order.params["order-id"].value.as_deref(), Some("order-1"));

        let fallback = order_follow_up_action(None, "checkout-1", true);
        assert_eq!(fallback.command, "gddy shopping checkout get <checkout-id>");
        assert!(fallback.description.contains("few seconds"));
        assert_eq!(
            fallback.params["checkout-id"].value.as_deref(),
            Some("checkout-1")
        );
    }

    #[test]
    fn interprets_a_successful_lookup_without_error_messages() {
        let actions = interpret_lookup_response(Some(LookupCatalogResponse::LookupResponse(
            LookupResponse(CatalogLookupLookupResponse::default()),
        )))
        .expect("no error messages");
        assert!(actions.is_empty());
    }

    #[test]
    fn interprets_an_error_severity_message_in_a_successful_lookup_as_an_error() {
        let response =
            LookupCatalogResponse::LookupResponse(LookupResponse(CatalogLookupLookupResponse {
                messages: vec![Message::Error(MessageError {
                    content: Some("catalog lookup failed upstream".to_owned()),
                    type_: Some("error".to_owned()),
                    ..Default::default()
                })],
                ..Default::default()
            }));
        let error = interpret_lookup_response(Some(response))
            .expect_err("an error-severity message must be reported");
        assert!(error.to_string().contains("catalog lookup failed upstream"));
    }

    #[test]
    fn interprets_a_typed_error_response_as_an_error() {
        let response =
            LookupCatalogResponse::ErrorResponse(ErrorResponse(json!({"code": "unavailable"})));
        assert!(interpret_lookup_response(Some(response)).is_err());
    }

    #[test]
    fn interprets_an_empty_response_as_no_actions() {
        assert!(
            interpret_lookup_response(None)
                .expect("empty response")
                .is_empty()
        );
    }

    fn required_agreement(
        key: &str,
        title: Option<&str>,
        url: Option<&str>,
        required: bool,
    ) -> RequiredAgreementSchema {
        RequiredAgreementSchema {
            key: Some(RequiredAgreementSchemaKey::try_from(key).expect("non-empty key")),
            title: title.map(|title| {
                RequiredAgreementSchemaTitle::try_from(title).expect("non-empty title")
            }),
            url: url.map(str::to_owned),
            required: Some(required),
            content: None,
        }
    }

    #[test]
    fn checkout_response_agreements_keep_their_required_flag() {
        let checkout: Checkout = serde_json::from_value(json!({
            "id": "checkout-1",
            "required_agreements": [
                {"key": "terms", "title": "Terms", "required": true, "url": "https://example.com/terms"},
                {"key": "promo", "title": "Promotions", "required": false, "content": "Optional."}
            ]
        }))
        .expect("checkout response decodes");

        assert_eq!(
            required_agreements(&checkout),
            vec![("terms", "Terms", Some("https://example.com/terms"))]
        );
    }

    #[test]
    fn completion_consent_serializes_as_agreement_keys_and_a_timestamp() {
        let checkout = Checkout {
            required_agreements: vec![required_agreement("terms", None, None, true)],
            ..Default::default()
        };
        let consent = serde_json::to_value(completion_consent(&checkout).expect("consent"))
            .expect("serialize consent");

        assert_eq!(consent["agreement_types"], json!(["terms"]));
        assert!(consent["agreed_at"].is_string(), "{consent}");
    }

    #[test]
    fn agreement_gate_requires_agree() {
        let checkout = Checkout {
            required_agreements: vec![required_agreement(
                "universal_terms_and_conditions",
                Some("Universal Terms of Service Agreement"),
                Some(
                    "https://www.godaddy.com/legal/agreements/universal-terms-of-service-agreement",
                ),
                true,
            )],
            ..Default::default()
        };
        let error = agreement_gate(&checkout, false, true).expect_err("must require --agree");
        assert!(
            error
                .to_string()
                .contains("Universal Terms of Service Agreement")
        );
        assert!(error.to_string().contains("universal_terms_and_conditions"));
        assert!(agreement_gate(&checkout, true, true).is_ok());
    }

    #[test]
    fn agreement_gate_includes_agent_note_only_when_requested() {
        let checkout = Checkout {
            required_agreements: vec![required_agreement("terms", None, None, true)],
            ..Default::default()
        };

        let with_note = agreement_gate(&checkout, false, true).expect_err("must require --agree");
        let envelope = cli_engine::build_error_envelope(&with_note, "shopping");
        assert!(
            envelope
                .fix
                .as_deref()
                .is_some_and(|f| f.contains("AI assistants:")),
            "{:?}",
            envelope.fix
        );
        // Regression: an agent that only named the agreement (no link) still
        // technically "showed the agreements" — the instruction must be
        // unambiguous that the link itself is required, not just the title.
        assert!(
            envelope
                .fix
                .as_deref()
                .is_some_and(|f| f.contains("title AND link")),
            "{:?}",
            envelope.fix
        );

        // `--output human`: a human reading their own terminal doesn't need to
        // be told to confirm the price with themselves.
        let without_note =
            agreement_gate(&checkout, false, false).expect_err("must require --agree");
        let envelope = cli_engine::build_error_envelope(&without_note, "shopping");
        assert!(
            envelope
                .fix
                .as_deref()
                .is_some_and(|f| !f.contains("AI assistants:")),
            "{:?}",
            envelope.fix
        );
    }

    #[test]
    fn completion_consent_includes_every_required_agreement() {
        let checkout = Checkout {
            required_agreements: vec![
                required_agreement("terms", None, None, true),
                required_agreement("optional_marketing", None, None, false),
                required_agreement("ssl", None, None, true),
            ],
            ..Default::default()
        };
        let consent = completion_consent(&checkout).expect("required consent");

        assert_eq!(
            consent
                .agreement_types
                .expect("agreement types")
                .iter()
                .map(|agreement_type| agreement_type.as_str())
                .collect::<Vec<_>>(),
            vec!["ssl", "terms"]
        );
        assert!(
            chrono::DateTime::parse_from_rfc3339(consent.agreed_at.as_deref().expect("timestamp"))
                .is_ok()
        );
    }

    fn reviewed_session() -> Value {
        json!({
            "id": "checkout-1",
            "status": "ready_for_complete",
            "currency": "USD",
            "totals": [
                {"type": "subtotal", "amount": 1_987},
                {"type": "fee", "amount": 30},
                {"type": "total", "amount": 2_017}
            ],
            "line_items": [{
                "quantity": 1,
                "item": {"id": "domain", "common_name": "example.com", "price": 1_987}
            }],
            "required_agreements": [{
                "key": "terms", "title": "Terms", "required": true
            }],
            "payment": {"instruments": [{"id": "payment-1", "selected": true}]}
        })
    }

    fn reviewed_code() -> String {
        review::confirmation_code(&reviewed_session()).expect("reviewable session")
    }

    #[test]
    fn ready_gate_only_accepts_a_session_that_is_ready_to_place() {
        let status = |status: Option<&str>| Checkout {
            status: status.map(str::to_owned),
            ..Default::default()
        };
        assert!(ready_gate(&status(Some("ready_for_complete"))).is_ok());

        for placed in ["completed", "complete_in_progress"] {
            let error = ready_gate(&status(Some(placed))).expect_err("already placed");
            let envelope = cli_engine::build_error_envelope(&error, "shopping");
            assert!(
                envelope
                    .fix
                    .as_deref()
                    .is_some_and(|fix| fix.contains("Do not place the order again")),
                "{placed}: {:?}",
                envelope.fix
            );
        }
        for other in [Some("incomplete"), Some("canceled"), None] {
            let error = ready_gate(&status(other)).expect_err("not ready");
            assert!(error.to_string().contains("isn't ready"), "{other:?}");
        }
    }

    #[test]
    fn payment_instrument_gate_rejects_a_different_method_than_the_selected_one() {
        let session = |instruments: Vec<(&str, bool)>| Checkout {
            payment: Some(Payment {
                instruments: instruments
                    .into_iter()
                    .map(
                        |(id, selected)| PaymentInstrumentSelectedPaymentInstrument {
                            id: Some(id.to_owned()),
                            selected: Some(selected),
                            ..Default::default()
                        },
                    )
                    .collect(),
            }),
            ..Default::default()
        };
        let selected = session(vec![("card-1", true), ("card-2", false)]);

        assert!(payment_instrument_gate(&selected, None).is_ok());
        assert!(payment_instrument_gate(&selected, Some("card-1")).is_ok());
        let error = payment_instrument_gate(&selected, Some("card-2"))
            .expect_err("a different card was never reviewed");
        let envelope = cli_engine::build_error_envelope(&error, "shopping");
        let fix = envelope.fix.expect("fix");
        assert!(fix.contains("checkout update"), "{fix}");
        assert!(!fix.contains("--agree"), "{fix}");

        let none_selected = session(vec![("card-1", false), ("card-2", false)]);
        assert!(payment_instrument_gate(&none_selected, Some("card-2")).is_ok());
    }

    #[test]
    fn confirmation_gate_requires_the_confirmation_code() {
        let error = confirmation_gate(&reviewed_session(), None, true)
            .expect_err("a missing code must stop the purchase");
        let envelope = cli_engine::build_error_envelope(&error, "shopping");

        assert!(error.to_string().contains("charges your account"));
        assert!(error.to_string().contains("Total: USD 20.17"));
        let fix = envelope.fix.expect("fix");
        assert!(fix.contains("--confirm <code>"), "{fix}");
        assert!(fix.contains("AI assistants:"), "{fix}");
        // The error must not hand over the code: it has to come from a review.
        assert!(!error.to_string().contains(&reviewed_code()));
        assert!(!fix.contains(&reviewed_code()));
    }

    #[test]
    fn confirmation_gate_omits_the_agent_note_for_humans() {
        let error = confirmation_gate(&reviewed_session(), None, false).expect_err("missing code");
        let envelope = cli_engine::build_error_envelope(&error, "shopping");

        assert!(
            envelope
                .fix
                .as_deref()
                .is_some_and(|fix| !fix.contains("AI assistants:"))
        );
    }

    #[test]
    fn confirmation_gate_accepts_the_code_of_the_reviewed_session() {
        assert!(confirmation_gate(&reviewed_session(), Some(&reviewed_code()), true).is_ok());
    }

    #[test]
    fn confirmation_gate_refuses_a_session_whose_total_changed_after_review() {
        let reviewed = reviewed_code();
        let mut repriced = reviewed_session();
        repriced["totals"][2]["amount"] = json!(2_717);

        let error = confirmation_gate(&repriced, Some(&reviewed), true)
            .expect_err("a re-priced session must not be placed");
        let envelope = cli_engine::build_error_envelope(&error, "shopping");

        assert!(error.to_string().contains("changed since it was reviewed"));
        assert!(error.to_string().contains("Total: USD 27.17"));
        assert!(
            envelope
                .fix
                .as_deref()
                .is_some_and(|fix| fix.contains("new confirmation code"))
        );
        assert!(
            !error.to_string().contains(
                &review::confirmation_code(&repriced).expect("repriced session has a code")
            )
        );
    }

    #[test]
    fn confirmation_gate_refuses_a_session_with_an_added_agreement() {
        let reviewed = reviewed_code();
        let mut changed = reviewed_session();
        changed["required_agreements"]
            .as_array_mut()
            .expect("agreements")
            .push(json!({"key": "registry_rules", "title": "Registry Rules", "required": true}));

        let error = confirmation_gate(&changed, Some(&reviewed), true)
            .expect_err("an agreement the customer never reviewed must not be accepted");

        assert!(error.to_string().contains("Registry Rules"));
    }

    #[test]
    fn confirmation_gate_refuses_a_session_with_an_added_free_item() {
        let reviewed = reviewed_code();
        let mut changed = reviewed_session();
        changed["line_items"]
            .as_array_mut()
            .expect("line items")
            .push(json!({
                "quantity": 1,
                "item": {"id": "trial", "common_name": "free-trial", "price": 0}
            }));

        assert!(confirmation_gate(&changed, Some(&reviewed), true).is_err());
    }

    #[test]
    fn confirmation_gate_refuses_a_code_from_another_session() {
        let mut other = reviewed_session();
        other["id"] = json!("checkout-2");
        let other_code = review::confirmation_code(&other).expect("code");

        assert!(confirmation_gate(&reviewed_session(), Some(&other_code), true).is_err());
    }

    #[test]
    fn confirmation_gate_refuses_when_the_session_cannot_be_confirmed() {
        let mut no_total = reviewed_session();
        no_total["totals"] = json!([]);

        // Whether or not a code was passed, the customer must not be sent to
        // copy a code from a review that can't show one.
        for confirm in [None, Some(reviewed_code())] {
            let error = confirmation_gate(&no_total, confirm.as_deref(), false)
                .expect_err("a session without a total can't be confirmed");
            let envelope = cli_engine::build_error_envelope(&error, "shopping");

            assert!(error.to_string().contains("can't be confirmed"), "{error}");
            assert!(
                envelope
                    .fix
                    .as_deref()
                    .is_some_and(|fix| fix.contains("don't place the order until")),
                "{:?}",
                envelope.fix
            );
        }
    }

    #[test]
    fn completion_consent_is_omitted_without_required_agreements() {
        assert!(completion_consent(&Checkout::default()).is_none());
    }

    #[test]
    fn validates_billing_address() {
        let address = billing_address(Some(
            r#"{"street_address":"123 Main St","address_locality":"Mountain View","address_country":"US"}"#,
        ))
        .expect("valid billing address")
        .expect("provided address");

        assert_eq!(address["address_locality"], "Mountain View");
        assert!(billing_address(Some("[]")).is_err());
        assert!(billing_address(Some(r#"{"city":"Mountain View"}"#)).is_err());
        assert!(billing_address(Some(r#"{"street_address":""}"#)).is_err());
    }

    fn instrument(id: &str, selected: bool) -> PaymentInstrumentSelectedPaymentInstrument {
        PaymentInstrumentSelectedPaymentInstrument {
            id: Some(id.to_owned()),
            selected: Some(selected),
            ..Default::default()
        }
    }

    #[test]
    fn builds_completion_body_from_currently_selected_payment_method() {
        let checkout = Checkout {
            payment: Some(Payment {
                instruments: vec![
                    instrument("payment-1", false),
                    instrument("payment-2", true),
                ],
            }),
            ..Default::default()
        };
        let body =
            selected_payment_body(&checkout).expect("selected payment method should be used");

        assert_eq!(body.0.instruments.len(), 1);
        assert_eq!(body.0.instruments[0].id, Some("payment-2".to_owned()));
        assert_eq!(body.0.instruments[0].selected, Some(true));
    }

    #[test]
    fn selected_payment_method_is_required_when_completion_omits_one() {
        let checkout = Checkout {
            payment: Some(Payment {
                instruments: vec![],
            }),
            ..Default::default()
        };
        let error =
            selected_payment_body(&checkout).expect_err("a selected payment method is required");

        assert!(error.to_string().contains("no payment method is selected"));
    }

    #[test]
    fn human_response_shows_completion_total_only_with_currency() {
        let response = checkout_completion_response(&json!({
            "id": "checkout-1",
            "status": "completed",
            "currency": "GBP",
            "totals": [
                {"type": "subtotal", "amount": 4788},
                {"type": "tax", "amount": 0},
                {"type": "total", "amount": 4788}
            ]
        }));

        assert_eq!(response["total"], "GBP 47.88");
        assert!(!response.to_string().contains("subtotal"));
        assert!(!response.to_string().contains("tax"));
    }

    #[test]
    fn human_response_omits_completion_total_without_currency() {
        let response = checkout_completion_response(&json!({
            "id": "checkout-1",
            "status": "completed",
            "totals": [{"type": "total", "amount": 4788}]
        }));

        assert!(response.get("total").is_some_and(Value::is_null));
        assert!(!response.to_string().contains("4788"));
    }
}
