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
/// Best-effort by design: the charge already happened when the request was
/// accepted, so a transient poll failure stops polling and reports the last
/// known state instead of failing the command.
pub(super) async fn poll_operation(
    client: &domains_client::Client,
    operation_id: &types::Uuid,
    mut progress: OperationProgress,
) -> OperationProgress {
    for _ in 0..MAX_POLLS {
        if is_terminal_status(&progress.status) {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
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
