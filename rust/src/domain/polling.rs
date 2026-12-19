//! Bounded polling of an async domain operation, shared by the commands that
//! charge the account (`purchase`, `renewal purchase`).

use std::time::Duration;

use domains_client::types;

use super::common::is_terminal_status;

/// How many times to re-check an operation before giving up, and how long to
/// wait between checks. Roughly one minute in total.
const MAX_POLLS: usize = 20;
const POLL_INTERVAL: Duration = Duration::from_secs(3);

/// The last known state of an operation: what the API said when it accepted the
/// request, updated by each poll.
pub(super) struct OperationProgress {
    pub(super) status: String,
    pub(super) order_id: Option<String>,
    /// The domain's new expiry, once a renewal completes.
    pub(super) expires_at: Option<String>,
    pub(super) error: Option<types::Error>,
}

/// Re-check `operation_id` until it reaches a terminal status or the polling
/// budget runs out, folding each answer into `progress`.
///
/// Always checks at least once, even when the request was accepted with a final
/// status: the operation record is the only place a failure's reason (and the
/// order a charge landed on) is reported.
///
/// Best-effort by design: the charge already happened when the request was
/// accepted, so a transient poll failure stops polling and reports the last
/// known state instead of failing the command.
pub(super) async fn poll_operation(
    client: &domains_client::Client,
    operation_id: &types::Uuid,
    mut progress: OperationProgress,
) -> OperationProgress {
    let mut checked = false;
    for _ in 0..MAX_POLLS {
        let terminal = is_terminal_status(&progress.status);
        if terminal && checked {
            break;
        }
        // Nothing to wait for when the status is already final.
        if !terminal {
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        checked = true;
        match client
            .get_operation()
            .operation_id(operation_id.clone())
            .send()
            .await
        {
            Ok(r) => {
                let op = r.into_inner();
                if let Some(s) = op.status {
                    progress.status = s.to_string();
                }
                progress.error = op.error;
                if let Some(result) = op.result {
                    if let Some(id) = result.order_id {
                        progress.order_id = Some(id);
                    }
                    if let Some(expires_at) = result.expires_at {
                        progress.expires_at = Some(expires_at.to_string());
                    }
                }
            }
            Err(_) => break,
        }
    }
    progress
}

#[cfg(test)]
mod tests {
    use httpmock::prelude::*;
    use serde_json::json;

    use super::*;

    fn client_for(server: &MockServer) -> domains_client::Client {
        domains_client::client_with_builder(
            reqwest::Client::builder(),
            &server.base_url(),
            "Bearer tok",
            "req-1",
        )
        .expect("build client")
    }

    fn accepted(status: &str) -> OperationProgress {
        OperationProgress {
            status: status.to_owned(),
            order_id: None,
            expires_at: None,
            error: None,
        }
    }

    // The operation record is the only place a failure's reason is reported,
    // so an operation accepted with a final status is still looked up once.
    #[tokio::test]
    async fn a_request_accepted_as_failed_is_still_looked_up_for_its_reason() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(GET).path("/v3/domains/operations/op-1");
                then.status(200).json_body(json!({
                    "status": "FAILED",
                    "error": {"name": "PAYMENT_DECLINED", "message": "card declined"}
                }));
            })
            .await;

        let progress = poll_operation(
            &client_for(&server),
            &types::Uuid("op-1".to_owned()),
            accepted("FAILED"),
        )
        .await;

        mock.assert_calls_async(1).await;
        assert_eq!(progress.status, "FAILED");
        let detail = super::super::common::format_operation_error(progress.error.as_ref());
        assert!(detail.contains("card declined"), "{detail}");
    }

    #[tokio::test]
    async fn a_completed_request_reports_the_order_and_new_expiry_from_the_lookup() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(GET).path("/v3/domains/operations/op-2");
                then.status(200).json_body(json!({
                    "status": "COMPLETED",
                    "result": {"orderId": "order-9", "expiresAt": "2029-03-15T00:00:00Z"}
                }));
            })
            .await;

        let progress = poll_operation(
            &client_for(&server),
            &types::Uuid("op-2".to_owned()),
            accepted("COMPLETED"),
        )
        .await;

        assert_eq!(progress.order_id.as_deref(), Some("order-9"));
        assert_eq!(progress.expires_at.as_deref(), Some("2029-03-15T00:00:00Z"));
    }

    #[tokio::test]
    async fn a_failed_lookup_keeps_the_last_known_state() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(GET).path("/v3/domains/operations/op-3");
                then.status(500);
            })
            .await;

        let progress = poll_operation(
            &client_for(&server),
            &types::Uuid("op-3".to_owned()),
            accepted("COMPLETED"),
        )
        .await;

        assert_eq!(progress.status, "COMPLETED");
        assert!(progress.error.is_none());
    }
}
