use std::num::NonZeroU64;

use appointments_client::types;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("HTTP error {status}: {body}")]
    Http { status: u16, body: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("request error: {0}")]
    Request(String),
    #[error("failed to decode Appointments API response: {0}")]
    Response(serde_json::Error),
    /// Local request body/patch failed to decode before any HTTP call.
    #[error("{0}")]
    InvalidRequest(String),
    #[error("failed to construct Appointments API client: {0}")]
    Build(#[from] appointments_client::BuildError),
}

impl From<ClientError> for crate::error::GddyError {
    fn from(value: ClientError) -> Self {
        match value {
            ClientError::Http { status, body } => Self::from_http(status, body, "appointments"),
            ClientError::Network(error) | ClientError::Request(error) => {
                Self::network(error).with_system("appointments")
            }
            ClientError::Response(error) => Self::unexpected(format!(
                "failed to decode Appointments API response: {error}"
            ))
            .with_system("appointments"),
            ClientError::InvalidRequest(message) => Self::validation(message)
                .with_fix(
                    "Provide a valid request body. For JSON Patch updates, use an RFC 6902 array \
                     such as [{\"op\":\"replace\",\"path\":\"/name\",\"value\":\"...\"}].",
                )
                .with_system("appointments"),
            ClientError::Build(error) => Self::config(format!(
                "failed to construct Appointments API client: {error}"
            ))
            .with_system("appointments"),
        }
    }
}

/// Decodes a local JSON Patch document without treating failures as API response errors.
pub(crate) fn parse_json_patch(patch: Value) -> Result<types::JsonPatchDocument, ClientError> {
    serde_json::from_value(patch).map_err(|error| {
        ClientError::InvalidRequest(format!("invalid JSON Patch document: {error}"))
    })
}

pub struct AppointmentsClient {
    client: appointments_client::Client,
}

impl AppointmentsClient {
    pub fn new(base_url: impl AsRef<str>, token: impl AsRef<str>) -> Result<Self, ClientError> {
        let client = appointments_client::client_with_builder(
            crate::http::api_client_builder(),
            base_url.as_ref(),
            &format!("Bearer {}", token.as_ref()),
            &uuid::Uuid::new_v4().to_string(),
        )
        .map_err(ClientError::Build)?;
        Ok(Self { client })
    }

    pub async fn list_tenants(
        &self,
        page_size: Option<u32>,
        page_token: Option<&str>,
        total_required: bool,
        status: Option<&str>,
    ) -> Result<types::TenantPage, ClientError> {
        let mut request = self.client.list_tenants();
        if let Some(page_size) = page_size.and_then(|n| NonZeroU64::new(u64::from(n))) {
            request = request.page_size(page_size);
        }
        if let Some(page_token) = page_token {
            request = request.page_token(page_token.to_owned());
        }
        if total_required {
            request = request.total_required(true);
        }
        if let Some(status) = status {
            request = request.status(status.to_owned());
        }
        response(request.send().await).await
    }

    pub async fn create_tenant(
        &self,
        body: types::CreateTenantRequest,
        idempotency_key: &str,
    ) -> Result<types::Tenant, ClientError> {
        response(
            self.client
                .create_tenant()
                .idempotency_key(idempotency_key.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn get_tenant(&self, tenant_id: &str) -> Result<types::Tenant, ClientError> {
        response(
            self.client
                .get_tenant()
                .tenant_id(tenant_id.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn update_tenant(
        &self,
        tenant_id: &str,
        patch: Value,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<types::Tenant, ClientError> {
        let body = parse_json_patch(patch)?;
        response(
            self.client
                .update_tenant()
                .tenant_id(tenant_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn delete_tenant(
        &self,
        tenant_id: &str,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<(), ClientError> {
        response_empty(
            self.client
                .delete_tenant()
                .tenant_id(tenant_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn list_bookings(
        &self,
        tenant_id: &str,
        page_size: Option<u32>,
        page_token: Option<&str>,
        start_time: Option<&str>,
        end_time: Option<&str>,
    ) -> Result<types::BookingPage, ClientError> {
        let mut request = self.client.list_bookings().tenant_id(tenant_id.to_owned());
        if let Some(page_size) = page_size.and_then(|n| NonZeroU64::new(u64::from(n))) {
            request = request.page_size(page_size);
        }
        if let Some(page_token) = page_token {
            request = request.page_token(page_token.to_owned());
        }
        if let Some(start_time) = start_time {
            request = request.start_time(start_time.to_owned());
        }
        if let Some(end_time) = end_time {
            request = request.end_time(end_time.to_owned());
        }
        response(request.send().await).await
    }

    pub async fn get_booking(
        &self,
        tenant_id: &str,
        booking_id: &str,
    ) -> Result<types::Booking, ClientError> {
        response(
            self.client
                .get_booking()
                .tenant_id(tenant_id.to_owned())
                .booking_id(booking_id.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn reserve_booking(
        &self,
        tenant_id: &str,
        body: types::ReserveBookingRequest,
        idempotency_key: &str,
    ) -> Result<types::Booking, ClientError> {
        response(
            self.client
                .reserve_booking()
                .tenant_id(tenant_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn find_available_slots(
        &self,
        tenant_id: &str,
        body: types::FindAvailableSlotsRequest,
        page_size: Option<u32>,
        page_token: Option<&str>,
    ) -> Result<types::AvailableSlotsPage, ClientError> {
        let mut request = self
            .client
            .find_available_slots()
            .tenant_id(tenant_id.to_owned())
            .body(body);
        if let Some(page_size) = page_size.and_then(|n| NonZeroU64::new(u64::from(n))) {
            request = request.page_size(page_size);
        }
        if let Some(page_token) = page_token {
            request = request.page_token(page_token.to_owned());
        }
        response(request.send().await).await
    }

    pub async fn update_booking_status(
        &self,
        tenant_id: &str,
        booking_id: &str,
        patch: Value,
        idempotency_key: &str,
        if_match: Option<&str>,
    ) -> Result<types::Booking, ClientError> {
        let body = parse_json_patch(patch)?;
        let mut request = self
            .client
            .update_booking_status()
            .tenant_id(tenant_id.to_owned())
            .booking_id(booking_id.to_owned())
            .idempotency_key(idempotency_key.to_owned())
            .body(body);
        if let Some(if_match) = if_match {
            request = request.if_match(if_match.to_owned());
        }
        response(request.send().await).await
    }

    pub async fn delete_booking(
        &self,
        tenant_id: &str,
        booking_id: &str,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<(), ClientError> {
        response_empty(
            self.client
                .delete_booking()
                .tenant_id(tenant_id.to_owned())
                .booking_id(booking_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn reschedule_booking(
        &self,
        tenant_id: &str,
        booking_id: &str,
        body: types::RescheduleBookingRequest,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<types::Booking, ClientError> {
        response(
            self.client
                .reschedule_booking()
                .tenant_id(tenant_id.to_owned())
                .booking_id(booking_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn reassign_booking_resources(
        &self,
        tenant_id: &str,
        booking_id: &str,
        body: types::ReassignBookingRequest,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<types::Booking, ClientError> {
        response(
            self.client
                .reassign_booking_resources()
                .tenant_id(tenant_id.to_owned())
                .booking_id(booking_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn replace_booking_participants(
        &self,
        tenant_id: &str,
        booking_id: &str,
        body: types::UpdateBookingParticipantsRequest,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<types::Booking, ClientError> {
        response(
            self.client
                .replace_booking_participants()
                .tenant_id(tenant_id.to_owned())
                .booking_id(booking_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn list_schedules(
        &self,
        tenant_id: &str,
        page_size: Option<u32>,
        page_token: Option<&str>,
        total_required: bool,
    ) -> Result<types::SchedulePage, ClientError> {
        let mut request = self.client.list_schedules().tenant_id(tenant_id.to_owned());
        if let Some(page_size) = page_size.and_then(|n| NonZeroU64::new(u64::from(n))) {
            request = request.page_size(page_size);
        }
        if let Some(page_token) = page_token {
            request = request.page_token(page_token.to_owned());
        }
        if total_required {
            request = request.total_required(true);
        }
        response(request.send().await).await
    }

    pub async fn create_schedule(
        &self,
        tenant_id: &str,
        body: types::CreateScheduleRequest,
        idempotency_key: &str,
    ) -> Result<types::Schedule, ClientError> {
        response(
            self.client
                .create_schedule()
                .tenant_id(tenant_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn get_schedule(
        &self,
        tenant_id: &str,
        schedule_id: &str,
    ) -> Result<types::Schedule, ClientError> {
        response(
            self.client
                .get_schedule()
                .tenant_id(tenant_id.to_owned())
                .schedule_id(schedule_id.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn update_schedule(
        &self,
        tenant_id: &str,
        schedule_id: &str,
        patch: Value,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<types::Schedule, ClientError> {
        let body = parse_json_patch(patch)?;
        response(
            self.client
                .update_schedule()
                .tenant_id(tenant_id.to_owned())
                .schedule_id(schedule_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn delete_schedule(
        &self,
        tenant_id: &str,
        schedule_id: &str,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<(), ClientError> {
        response_empty(
            self.client
                .delete_schedule()
                .tenant_id(tenant_id.to_owned())
                .schedule_id(schedule_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .send()
                .await,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn list_schedule_overrides(
        &self,
        tenant_id: &str,
        schedule_id: &str,
        page_size: Option<u32>,
        page_token: Option<&str>,
        total_required: bool,
        start_time: Option<&str>,
        end_time: Option<&str>,
    ) -> Result<types::ScheduleOverridePage, ClientError> {
        let mut request = self
            .client
            .list_schedule_overrides()
            .tenant_id(tenant_id.to_owned())
            .schedule_id(schedule_id.to_owned());
        if let Some(page_size) = page_size.and_then(|n| NonZeroU64::new(u64::from(n))) {
            request = request.page_size(page_size);
        }
        if let Some(page_token) = page_token {
            request = request.page_token(page_token.to_owned());
        }
        if total_required {
            request = request.total_required(true);
        }
        if let Some(start_time) = start_time {
            request = request.start_time(start_time.to_owned());
        }
        if let Some(end_time) = end_time {
            request = request.end_time(end_time.to_owned());
        }
        response(request.send().await).await
    }

    pub async fn create_schedule_override(
        &self,
        tenant_id: &str,
        schedule_id: &str,
        body: types::CreateScheduleOverrideRequest,
        idempotency_key: &str,
    ) -> Result<types::ScheduleOverride, ClientError> {
        response(
            self.client
                .create_schedule_override()
                .tenant_id(tenant_id.to_owned())
                .schedule_id(schedule_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn get_schedule_override(
        &self,
        tenant_id: &str,
        schedule_id: &str,
        override_id: &str,
    ) -> Result<types::ScheduleOverride, ClientError> {
        response(
            self.client
                .get_schedule_override()
                .tenant_id(tenant_id.to_owned())
                .schedule_id(schedule_id.to_owned())
                .override_id(override_id.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn update_schedule_override(
        &self,
        tenant_id: &str,
        schedule_id: &str,
        override_id: &str,
        patch: Value,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<types::ScheduleOverride, ClientError> {
        let body = parse_json_patch(patch)?;
        response(
            self.client
                .update_schedule_override()
                .tenant_id(tenant_id.to_owned())
                .schedule_id(schedule_id.to_owned())
                .override_id(override_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn delete_schedule_override(
        &self,
        tenant_id: &str,
        schedule_id: &str,
        override_id: &str,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<(), ClientError> {
        response_empty(
            self.client
                .delete_schedule_override()
                .tenant_id(tenant_id.to_owned())
                .schedule_id(schedule_id.to_owned())
                .override_id(override_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn list_resources(
        &self,
        tenant_id: &str,
        page_size: Option<u32>,
        page_token: Option<&str>,
        total_required: bool,
        status: Option<&str>,
        type_: Option<&str>,
    ) -> Result<types::ResourcePage, ClientError> {
        let mut request = self.client.list_resources().tenant_id(tenant_id.to_owned());
        if let Some(page_size) = page_size.and_then(|n| NonZeroU64::new(u64::from(n))) {
            request = request.page_size(page_size);
        }
        if let Some(page_token) = page_token {
            request = request.page_token(page_token.to_owned());
        }
        if total_required {
            request = request.total_required(true);
        }
        if let Some(status) = status {
            request = request.status(status.to_owned());
        }
        if let Some(type_) = type_ {
            request = request.type_(type_.to_owned());
        }
        response(request.send().await).await
    }

    pub async fn create_resource(
        &self,
        tenant_id: &str,
        body: types::CreateResourceRequest,
        idempotency_key: &str,
    ) -> Result<types::Resource, ClientError> {
        response(
            self.client
                .create_resource()
                .tenant_id(tenant_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn get_resource(
        &self,
        tenant_id: &str,
        resource_id: &str,
    ) -> Result<types::Resource, ClientError> {
        response(
            self.client
                .get_resource()
                .tenant_id(tenant_id.to_owned())
                .resource_id(resource_id.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn update_resource(
        &self,
        tenant_id: &str,
        resource_id: &str,
        patch: Value,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<types::Resource, ClientError> {
        let body = parse_json_patch(patch)?;
        response(
            self.client
                .update_resource()
                .tenant_id(tenant_id.to_owned())
                .resource_id(resource_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn delete_resource(
        &self,
        tenant_id: &str,
        resource_id: &str,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<(), ClientError> {
        response_empty(
            self.client
                .delete_resource()
                .tenant_id(tenant_id.to_owned())
                .resource_id(resource_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn list_services(
        &self,
        tenant_id: &str,
        page_size: Option<u32>,
        page_token: Option<&str>,
        total_required: bool,
    ) -> Result<types::ServicePage, ClientError> {
        let mut request = self.client.list_services().tenant_id(tenant_id.to_owned());
        if let Some(page_size) = page_size.and_then(|n| NonZeroU64::new(u64::from(n))) {
            request = request.page_size(page_size);
        }
        if let Some(page_token) = page_token {
            request = request.page_token(page_token.to_owned());
        }
        if total_required {
            request = request.total_required(true);
        }
        response(request.send().await).await
    }

    pub async fn create_service(
        &self,
        tenant_id: &str,
        body: types::CreateServiceRequest,
        idempotency_key: &str,
    ) -> Result<types::Service, ClientError> {
        response(
            self.client
                .create_service()
                .tenant_id(tenant_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn get_service(
        &self,
        tenant_id: &str,
        service_id: &str,
    ) -> Result<types::Service, ClientError> {
        response(
            self.client
                .get_service()
                .tenant_id(tenant_id.to_owned())
                .service_id(service_id.to_owned())
                .send()
                .await,
        )
        .await
    }

    pub async fn update_service(
        &self,
        tenant_id: &str,
        service_id: &str,
        patch: Value,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<types::Service, ClientError> {
        let body = parse_json_patch(patch)?;
        response(
            self.client
                .update_service()
                .tenant_id(tenant_id.to_owned())
                .service_id(service_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .body(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn delete_service(
        &self,
        tenant_id: &str,
        service_id: &str,
        idempotency_key: &str,
        if_match: &str,
    ) -> Result<(), ClientError> {
        response_empty(
            self.client
                .delete_service()
                .tenant_id(tenant_id.to_owned())
                .service_id(service_id.to_owned())
                .idempotency_key(idempotency_key.to_owned())
                .if_match(if_match.to_owned())
                .send()
                .await,
        )
        .await
    }
}

async fn response<T>(
    result: Result<progenitor_client::ResponseValue<T>, appointments_client::Error<types::Error>>,
) -> Result<T, ClientError> {
    match result {
        Ok(response) => Ok(response.into_inner()),
        Err(appointments_client::Error::ErrorResponse(response)) => {
            let status = response.status().as_u16();
            let body = serde_json::to_string(response.as_ref()).unwrap_or_default();
            Err(ClientError::Http { status, body })
        }
        Err(appointments_client::Error::UnexpectedResponse(response)) => {
            let status = response.status().as_u16();
            let body = response.text().await.unwrap_or_default();
            Err(ClientError::Http { status, body })
        }
        Err(appointments_client::Error::CommunicationError(error)) => {
            Err(ClientError::Network(error.to_string()))
        }
        Err(appointments_client::Error::InvalidResponsePayload(_, error)) => {
            Err(ClientError::Response(error))
        }
        Err(error) => Err(ClientError::Request(error.to_string())),
    }
}

async fn response_empty(
    result: Result<progenitor_client::ResponseValue<()>, appointments_client::Error<types::Error>>,
) -> Result<(), ClientError> {
    response(result).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cli_engine::DetailedError;

    #[test]
    fn object_patch_is_invalid_request() {
        let err = parse_json_patch(serde_json::json!({})).expect_err("object is not a patch");
        assert!(
            matches!(err, ClientError::InvalidRequest(_)),
            "expected InvalidRequest, got {err:?}"
        );
        let mapped = crate::error::GddyError::from(err);
        assert_eq!(mapped.error_code(), crate::error::codes::VALIDATION_ERROR);
    }
}
