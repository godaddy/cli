use std::{future::Future, time::Duration};

use cli_engine::{CommandContext, Credential};
use hosting_client::{
    execution_transport::{ResponseMetadata, with_response_metadata},
    types::{Execution, ExecutionOutput, ExecutionRunnerList, LogSource},
};
use progenitor_client::{Error, ResponseValue};
use reqwest::header::HeaderValue;

use super::errors::{ExecutionError, retry_delay};
use crate::{environments, hosting::common::make_client_for_credential};

pub(super) struct ExecutionClient {
    api: hosting_client::Client,
    pub(super) credential: Credential,
    pub(super) env: environments::GddyEnvConfig,
}

pub(super) struct Reply<T> {
    pub(super) data: T,
    metadata: ResponseMetadata,
}

impl<T> Reply<T> {
    pub(super) fn retry_after(&self) -> Option<Duration> {
        retry_delay(&self.metadata.headers, false)
    }

    pub(super) fn invalid(&self) -> ExecutionError {
        response_error(&self.metadata, None, true)
    }
}

impl ExecutionClient {
    pub(super) fn new(ctx: &CommandContext, credential: Credential) -> cli_engine::Result<Self> {
        let env = ctx.environment_config::<environments::GddyEnvConfig>()?;
        let api = make_client_for_credential(&env.api_url, &credential.token).execution_api()?;
        Ok(Self {
            api,
            credential,
            env,
        })
    }

    pub(super) async fn runners(
        &self,
        app: &str,
    ) -> Result<Reply<ExecutionRunnerList>, ExecutionError> {
        send(self.api.list_execution_runners().app_id(app).send()).await
    }

    pub(super) async fn submit(
        &self,
        app: &str,
        body: &Execution,
        key: &str,
    ) -> Result<Reply<Execution>, ExecutionError> {
        let reply = send(
            self.api
                .create_execution()
                .app_id(app)
                .body(body.clone())
                .idempotency_key(key)
                .send(),
        )
        .await?;
        Ok(Reply {
            data: reply.data.0,
            metadata: reply.metadata,
        })
    }

    pub(super) async fn get(
        &self,
        app: &str,
        id: &str,
    ) -> Result<Reply<Execution>, ExecutionError> {
        let reply = send(self.api.get_execution().app_id(app).execution_id(id).send()).await?;
        Ok(Reply {
            data: reply.data.0,
            metadata: reply.metadata,
        })
    }

    pub(super) async fn output(
        &self,
        app: &str,
        id: &str,
        stream: &str,
    ) -> Result<Reply<ExecutionOutput>, ExecutionError> {
        send(
            self.api
                .get_execution_output()
                .app_id(app)
                .execution_id(id)
                .stream(LogSource(stream.into()))
                .send(),
        )
        .await
    }
}

async fn send<T>(
    request: impl Future<Output = Result<ResponseValue<T>, Error<()>>>,
) -> Result<Reply<T>, ExecutionError> {
    let id =
        HeaderValue::from_str(&uuid::Uuid::new_v4().to_string()).expect("UUID is a valid header");
    let (result, metadata) = with_response_metadata(id, request).await;
    match result {
        Ok(response) => Ok(Reply {
            data: response.into_inner(),
            metadata,
        }),
        Err(Error::UnexpectedResponse(response)) => {
            let body = response.bytes().await.ok();
            Err(response_error(&metadata, body.as_deref(), false))
        }
        // Progenitor's error Display and Debug can include the entire payload.
        Err(_) => Err(response_error(
            &metadata,
            None,
            metadata.status.is_some_and(|status| status.is_success()),
        )),
    }
}

fn response_error(
    metadata: &ResponseMetadata,
    body: Option<&[u8]>,
    malformed: bool,
) -> ExecutionError {
    ExecutionError::new(
        metadata.status,
        &metadata.headers,
        metadata.request_id.to_str().expect("request id is ASCII"),
        body,
        malformed,
    )
}
