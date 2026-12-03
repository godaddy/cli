//! The client every `gddy commerce catalog` command uses to run a typed GraphQL
//! operation against a store's catalog subgraph.
//!
//! It adds what the subgraph needs on top of `graphql_client`: the store-scoped
//! path, the `x-store-id` header, unset variables left out of the request, and
//! failures mapped to coded `commerce` errors. Requests go through the shared
//! HTTP client builder and the transport observer, like the other clients, but
//! the observer is shown only methods, URLs, headers and statuses: the catalog
//! holds merchant data, so request and response bodies stay out of
//! `--debug transport` traces.

use std::collections::BTreeSet;

use cli_engine::{CliCoreError, CommandContext, Result};
use generated_client_support::{
    build_authenticated_http_client, execute_and_observe_metadata_only,
    notify_request_metadata_only, validate_base_url,
};
use graphql_client::{Error as GraphqlError, GraphQLQuery, Response};
use reqwest::{Client as HttpClient, ClientBuilder};
use serde_json::{Value, from_value};
use uuid::Uuid;

use super::operations::{
    Product, ProductArchive, ProductCreate, ProductList, ProductUpdate, Variant, VariantArchive,
    VariantCreate, VariantList, VariantUpdate, product, product_archive, product_create,
    product_list, product_update, variant, variant_archive, variant_create, variant_list,
    variant_update,
};
use crate::{
    api::http::encode_path_segment, commerce::client::http_error, environments, error::GddyError,
    http,
};

/// Name the catalog is reported under in error envelopes.
const SYSTEM: &str = "commerce";

/// The `extensions.code` values this client acts on. Everything else an error
/// carries is the API's own free text, which can quote merchant values, so it is
/// never shown: messages are written here, keyed by code.
///
/// A request the subgraph refuses for being malformed.
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";
/// A caller the subgraph will not serve for this store.
const UNAUTHORIZED: &str = "UNAUTHORIZED";
/// A query the subgraph's schema does not accept, which is a bug in this client.
const QUERY_REJECTED: &str = "GRAPHQL_VALIDATION_FAILED";
/// What the subgraph says to a request it cannot act on. For a listing that
/// carries a cursor, the cursor is what it cannot act on: a made-up one is
/// refused with this code, where a real one never is.
const BAD_REQUEST: &str = "BAD_REQUEST";
/// What the subgraph says when a mutation names a product the store does not
/// have. A query for one says `null` instead.
const NOT_FOUND: &str = "NOT_FOUND";
/// What it says when a mutation names a product to put something in that the store
/// does not have.
const ENTITY_NOT_FOUND: &str = "ENTITY_NOT_FOUND";
/// What it says when a value that has to be unique, such as a variant's code or
/// handle, is already taken.
const CONFLICT: &str = "CONFLICT";
/// The most variants one `createSkus` request takes.
pub(super) const VARIANT_BATCH_LIMIT: usize = 25;

/// What to try for a failure that no change to the command's input can repair:
/// a query gddy itself sends, or an answer it cannot read. The default hint for
/// an unexpected error says to retry with corrected input, which would send the
/// user looking for a mistake they did not make.
const NOT_FIXABLE_BY_INPUT: &str = "Retry. If it keeps failing, update gddy with `gddy update apply` and \
     report it, naming the message above.";

/// What a run of variant creations did: the variants that were made, in order, and
/// why it stopped short, if it did.
pub(super) struct VariantBatch {
    pub(super) created: Vec<variant_create::VariantCreateCreateSkus>,
    pub(super) failure: Option<VariantBatchFailure>,
}

/// Why a run of variant creations stopped.
pub(super) enum VariantBatchFailure {
    /// The store does not have the product.
    ProductNotFound,
    /// The API refused a request, or its answer could not be used.
    Error(CliCoreError),
}

/// A client for one store's catalog subgraph.
pub(super) struct CatalogClient {
    http: HttpClient,
    base_url: String,
    store_id: String,
    env: String,
}

impl CatalogClient {
    /// Builds a client that sends `token` as a bearer credential.
    ///
    /// `builder` carries the shared transport policy (user agent, timeouts).
    /// `store_id` must already be a canonical store id; `env` only shapes the
    /// text of errors about a store that is not there.
    ///
    /// # Errors
    ///
    /// A config error if `base_url` is not HTTPS (plain HTTP is allowed only on
    /// a loopback host), or if the credential or client cannot be built.
    pub(super) fn new(
        builder: ClientBuilder,
        base_url: &str,
        token: &str,
        store_id: &str,
        env: &str,
    ) -> Result<Self> {
        validate_base_url(base_url).map_err(config_error)?;
        let http = build_authenticated_http_client(
            builder,
            &format!("Bearer {token}"),
            &Uuid::new_v4().to_string(),
        )
        .map_err(config_error)?;
        Ok(Self {
            http,
            base_url: base_url.trim_end_matches('/').to_owned(),
            store_id: store_id.to_owned(),
            env: env.to_owned(),
        })
    }

    /// A client for the active environment, authenticated with a token that
    /// carries `scopes` (prompting for consent if the login lacks them).
    pub(super) async fn connect(
        ctx: &CommandContext,
        store_id: &str,
        scopes: &[&str],
    ) -> Result<Self> {
        http::ensure_generated_client_transport_observer_registered();
        let required: Vec<String> = scopes.iter().map(|scope| (*scope).to_owned()).collect();
        let token = ctx.credential_with_scopes(&required).await?.token;
        let env = &ctx.middleware.env;
        let base_url = environments::resolve(env)?.api_url;
        Self::new(http::api_client_builder(), &base_url, &token, store_id, env)
    }

    /// Runs one operation and returns its typed data.
    ///
    /// A non-empty `errors` array is a failure even on HTTP 200 and even beside
    /// partial `data`: a caller wants a complete result or the reason it is
    /// missing. No part of a response body reaches an error, and neither does the
    /// text of an `errors` entry: see [`graphql_error`].
    ///
    /// `fields` are the root fields the operation selects, and any nullable field
    /// below one whose absence would read as "nothing there" (see [`answers`]). A
    /// server answers with an entry for each, `null` when there is nothing, so one
    /// that is absent means the answer is not an answer to this query. Without that check a
    /// `data` that is empty, or holds something else, reads as "no results", and
    /// a broken response would look like an empty catalog.
    async fn send<Q: GraphQLQuery>(
        &self,
        variables: Q::Variables,
        fields: &[&str],
        on_bad_request: fn() -> CliCoreError,
    ) -> Result<Q::ResponseData> {
        self.exchange::<Q>(variables, fields, on_bad_request, false)
            .await?
            .ok_or_else(|| malformed("it did not contain what was asked for"))
    }

    /// [`send`](Self::send), except that with `missing_is_none` an answer whose
    /// only error is `NOT_FOUND` is `None`: the mutation named something the
    /// store does not have, which is not a failure of the request.
    async fn exchange<Q: GraphQLQuery>(
        &self,
        variables: Q::Variables,
        fields: &[&str],
        on_bad_request: fn() -> CliCoreError,
        missing_is_none: bool,
    ) -> Result<Option<Q::ResponseData>> {
        let mut payload = serde_json::to_value(Q::build_query(variables)).map_err(|_| {
            GddyError::unexpected("the catalog request could not be built")
                .with_fix(NOT_FIXABLE_BY_INPUT)
                .with_system(SYSTEM)
                .into_cli_error()
        })?;
        if let Some(variables) = payload.get_mut("variables") {
            omit_unset(variables);
        }

        let url = format!(
            "{}/v2/commerce/stores/{}/catalog-subgraph",
            self.base_url,
            encode_path_segment(&self.store_id)
        );
        let request = self
            .http
            .post(url)
            .header("x-store-id", &self.store_id)
            .json(&payload)
            .build()
            .map_err(|error| {
                GddyError::unexpected(format!("the catalog request could not be built: {error}"))
                    .with_fix(NOT_FIXABLE_BY_INPUT)
                    .with_system(SYSTEM)
                    .into_cli_error()
            })?;
        notify_request_metadata_only(&request);
        let response = execute_and_observe_metadata_only(&self.http, request)
            .await
            .map_err(network_error)?;

        // An error status is mapped by the status alone, so its body is never
        // read: a body that is cut off or times out must not turn a 404 or 401
        // into a network error and lose the advice that goes with it.
        let status = response.status();
        if !status.is_success() {
            return Err(http_error(status.as_u16(), &self.store_id, &self.env));
        }
        let bytes = response.bytes().await.map_err(network_error)?;

        // serde's message can quote the value it choked on, so only the position
        // of a syntax error is reported, and nothing of a shape mismatch.
        let parsed: Response<Value> = serde_json::from_slice(&bytes).map_err(|error| {
            GddyError::unexpected(format!(
                "the Commerce API sent an answer that could not be read (line {}, column {})",
                error.line(),
                error.column()
            ))
            .with_fix(NOT_FIXABLE_BY_INPUT)
            .with_system(SYSTEM)
            .into_cli_error()
        })?;
        if let Some(errors) = parsed.errors.filter(|errors| !errors.is_empty()) {
            if missing_is_none
                && errors
                    .iter()
                    .all(|error| matches!(error_code(error), Some(NOT_FOUND | ENTITY_NOT_FOUND)))
            {
                return Ok(None);
            }
            return Err(graphql_error(
                &errors,
                &self.store_id,
                &self.env,
                on_bad_request,
            ));
        }
        let data = parsed
            .data
            .ok_or_else(|| malformed("it had neither data nor an error"))?;
        if !answers(&data, fields) {
            return Err(malformed("it did not contain what was asked for"));
        }
        from_value(data)
            .map(Some)
            .map_err(|_| malformed("it was not shaped as expected"))
    }

    /// One product, by id. `None` when the store has no product with that id,
    /// which the API says with an explicit `null` and which is not a failure of
    /// the request.
    pub(super) async fn get_product(&self, id: &str) -> Result<Option<product::ProductSkuGroup>> {
        let data = self
            .send::<Product>(
                product::Variables { id: id.to_owned() },
                &["skuGroup"],
                request_refused,
            )
            .await?;
        Ok(data.sku_group)
    }

    /// One page of products (`skuGroups`), `first` at a time after the cursor
    /// `after`, optionally only those whose status is one of `status`. `None`
    /// when the store has no products connection at all, which the schema allows
    /// and which is not the same as an empty page.
    ///
    /// A cursor the subgraph refuses is reported as a bad `--continue` token and
    /// not as a failure of the request, since a cursor is the only thing here
    /// that a person can have mistyped.
    pub(super) async fn list_products(
        &self,
        first: i64,
        after: Option<&str>,
        status: Option<&[String]>,
    ) -> Result<Option<product_list::ProductListSkuGroups>> {
        let data = self
            .send::<ProductList>(
                product_list::Variables {
                    first: Some(first),
                    after: after.map(str::to_owned),
                    status: status.map(|values| product_list::SKUGroupStatusFilter {
                        eq: None,
                        in_: Some(values.to_vec()),
                    }),
                },
                &["skuGroups.edges"],
                if after.is_some() {
                    bad_continue_token
                } else {
                    request_refused
                },
            )
            .await?;
        if let Some(page) = &data.sku_groups {
            check_page(page)?;
        }
        Ok(data.sku_groups)
    }

    /// One variant, by id. `None` when the store has no variant with that id,
    /// which the API says with an explicit `null`.
    pub(super) async fn get_variant(&self, id: &str) -> Result<Option<variant::VariantSku>> {
        let data = self
            .send::<Variant>(
                variant::Variables { id: id.to_owned() },
                &["sku"],
                request_refused,
            )
            .await?;
        Ok(data.sku)
    }

    /// One page of a product's variants, `first` at a time after the cursor
    /// `after`, optionally only those whose status is one of `status`. `None`
    /// when the store has no product with that id; a product with no variants is
    /// an empty page.
    ///
    /// A cursor the subgraph refuses is reported as a bad `--continue` token.
    /// One taken from another product's list is not refused but read as the end
    /// of this one, so the caller binds a token to its product.
    pub(super) async fn list_variants(
        &self,
        product_id: &str,
        first: i64,
        after: Option<&str>,
        status: Option<&[String]>,
    ) -> Result<Option<variant_list::VariantListSkuGroup>> {
        let data = self
            .send::<VariantList>(
                variant_list::Variables {
                    id: product_id.to_owned(),
                    first: Some(first),
                    after: after.map(str::to_owned),
                    status: status.map(|values| variant_list::SKUStatusFilter {
                        eq: None,
                        in_: Some(values.to_vec()),
                    }),
                },
                &["skuGroup.skus.edges"],
                if after.is_some() {
                    bad_continue_token
                } else {
                    request_refused
                },
            )
            .await?;
        if let Some(skus) = data
            .sku_group
            .as_ref()
            .and_then(|group| group.skus.as_ref())
        {
            check_connection(
                skus.page_info.has_next_page,
                skus.page_info.end_cursor.as_deref(),
                skus.edges
                    .iter()
                    .flatten()
                    .all(|edge| edge.as_ref().is_some_and(|edge| edge.node.is_some())),
                "variant",
            )?;
        }
        Ok(data.sku_group)
    }

    /// Creates variants of a product, 25 to a request, in the order given. Each
    /// request is all or nothing, so a failure leaves the earlier requests' variants
    /// created and none of its own: `created` is what was made before it, and
    /// `failure` is why the rest was not. `failure` is `None` when every one was.
    /// The product is not found when the API says so, and `created` is then
    /// whatever came before.
    pub(super) async fn create_variants(
        &self,
        inputs: Vec<variant_create::CreateSKUInput>,
    ) -> VariantBatch {
        let mut created = Vec::new();
        let mut remaining = inputs;
        while !remaining.is_empty() {
            let rest = remaining.split_off(remaining.len().min(VARIANT_BATCH_LIMIT));
            let sent = remaining.len();
            let answered = self
                .exchange::<VariantCreate>(
                    variant_create::Variables { input: remaining },
                    &["createSkus"],
                    request_refused,
                    true,
                )
                .await;
            let made = match answered {
                Ok(Some(data)) => data.create_skus,
                Ok(None) => {
                    return VariantBatch {
                        created,
                        failure: Some(VariantBatchFailure::ProductNotFound),
                    };
                }
                Err(error) => {
                    return VariantBatch {
                        created,
                        failure: Some(VariantBatchFailure::Error(error)),
                    };
                }
            };
            match made {
                Some(made) if made.len() == sent => created.extend(made),
                _ => {
                    return VariantBatch {
                        created,
                        failure: Some(VariantBatchFailure::Error(malformed(
                            "it did not contain the variants that were created",
                        ))),
                    };
                }
            }
            remaining = rest;
        }
        VariantBatch {
            created,
            failure: None,
        }
    }

    /// Changes a variant's own fields. `None` when the store has no variant with
    /// that id.
    pub(super) async fn update_variant(
        &self,
        id: &str,
        input: variant_update::MutationUpdateSkuInput,
    ) -> Result<Option<variant_update::VariantUpdateUpdateSku>> {
        let data = self
            .exchange::<VariantUpdate>(
                variant_update::Variables {
                    id: id.to_owned(),
                    input,
                },
                &["updateSku"],
                request_refused,
                true,
            )
            .await?;
        Ok(data.and_then(|data| data.update_sku))
    }

    /// Archives a variant. `None` when the store has no variant with that id.
    pub(super) async fn archive_variant(
        &self,
        id: &str,
    ) -> Result<Option<variant_archive::VariantArchiveArchiveSku>> {
        let data = self
            .exchange::<VariantArchive>(
                variant_archive::Variables { id: id.to_owned() },
                &["archiveSku"],
                request_refused,
                true,
            )
            .await?;
        Ok(data.and_then(|data| data.archive_sku))
    }

    /// Creates a product and returns it as the API stored it. The API answers
    /// with the product it made, so an answer that is `null` is not a created
    /// product and is refused as a malformed one.
    pub(super) async fn create_product(
        &self,
        input: product_create::MutationCreateSkuGroupInput,
    ) -> Result<product_create::ProductCreateCreateSkuGroup> {
        let data = self
            .send::<ProductCreate>(
                product_create::Variables { input },
                &["createSkuGroup"],
                request_refused,
            )
            .await?;
        data.create_sku_group
            .ok_or_else(|| malformed("it did not contain the product that was created"))
    }

    /// Changes a product's own fields. `None` when the store has no product with
    /// that id, which the API says with an explicit `null`.
    pub(super) async fn update_product(
        &self,
        id: &str,
        input: product_update::MutationUpdateSkuGroupInput,
    ) -> Result<Option<product_update::ProductUpdateUpdateSkuGroup>> {
        let data = self
            .exchange::<ProductUpdate>(
                product_update::Variables {
                    id: id.to_owned(),
                    input,
                },
                &["updateSkuGroup"],
                request_refused,
                true,
            )
            .await?;
        Ok(data.and_then(|data| data.update_sku_group))
    }

    /// Archives a product, and its variants too when `variants` is set. `None`
    /// when the store has no product with that id.
    pub(super) async fn archive_product(
        &self,
        id: &str,
        variants: bool,
    ) -> Result<Option<product_archive::ProductArchiveArchiveSkuGroup>> {
        let data = self
            .exchange::<ProductArchive>(
                product_archive::Variables {
                    id: id.to_owned(),
                    cascade_archive: variants
                        .then_some(product_archive::CascadeArchiveInput { skus: Some(true) }),
                },
                &["archiveSkuGroup"],
                request_refused,
                true,
            )
            .await?;
        Ok(data.and_then(|data| data.archive_sku_group))
    }
}

/// Removes every object member that is `null` from `variables`, at any depth.
///
/// `graphql_client` writes an unset optional as `null`, but the subgraph rejects
/// that: an unset filter variable is a `VALIDATION_ERROR`, and so is an unset
/// member inside a filter that is set (`{ "eq": null, "in": ["ACTIVE"] }`),
/// while the same query with the member absent succeeds. An optional that is
/// `None` is the only way a `null` object member gets here, so removing them is
/// exactly "leave out what was not set".
///
/// A `null` that is an element of a list is a value, not an unset member, and is
/// kept, as is every other value, including `false`, `0` and the empty string.
fn omit_unset(variables: &mut Value) {
    match variables {
        Value::Object(members) => {
            members.retain(|_, member| !member.is_null());
            members.values_mut().for_each(omit_unset);
        }
        Value::Array(items) => items.iter_mut().for_each(omit_unset),
        _ => {}
    }
}

/// A coded error for what the API reported in a response's `errors` array.
///
/// Only the `extensions.code` of each error decides the result. An error's own
/// `message` is the API's free text and can quote the merchant values that were
/// submitted, including in a 200 response, so it is never shown, and neither is
/// anything else in the error that is not a plain identifier.
fn graphql_error(
    errors: &[GraphqlError],
    store_id: &str,
    env: &str,
    on_bad_request: fn() -> CliCoreError,
) -> CliCoreError {
    let has = |code: &str| errors.iter().any(|error| error_code(error) == Some(code));
    if has(UNAUTHORIZED) {
        return http_error(403, store_id, env);
    }
    // What the subgraph says to a request it cannot act on. Which part of the
    // request that is depends on the operation, so the caller says what it means.
    if has(BAD_REQUEST) {
        return on_bad_request();
    }
    if has(CONFLICT) {
        return GddyError::validation("that code or handle is already in use")
            .with_fix(
                "Use a different --code or --handle. A handle is made from the \
                name when --handle is left off, so two with the same name each \
                need a --handle.",
            )
            .with_system(SYSTEM)
            .into_cli_error();
    }
    if has(VALIDATION_ERROR) {
        return GddyError::validation(describe_refusal(errors))
            .with_system(SYSTEM)
            .into_cli_error();
    }
    if has(QUERY_REJECTED) {
        return GddyError::unexpected(
            "the Commerce API rejected a query this version of gddy sends; this is a bug in gddy",
        )
        .with_fix(NOT_FIXABLE_BY_INPUT)
        .with_system(SYSTEM)
        .into_cli_error();
    }
    let codes: BTreeSet<&str> = errors
        .iter()
        .filter_map(error_code)
        .filter(|code| is_plain(code))
        .collect();
    let message = if codes.is_empty() {
        "the Commerce API reported an error".to_owned()
    } else {
        let codes: Vec<&str> = codes.into_iter().collect();
        format!("the Commerce API reported an error ({})", codes.join(", "))
    };
    GddyError::from_graphql(message, SYSTEM)
        .with_fix("Try again. If it keeps failing, report it with the message above.")
        .into_cli_error()
}

fn error_code(error: &GraphqlError) -> Option<&str> {
    error.extensions.as_ref()?.get("code")?.as_str()
}

/// What a refused request says, built from the fields the API lists beside its
/// message. Each field's code and path must be plain identifiers; one that is
/// not is left out rather than shown.
fn describe_refusal(errors: &[GraphqlError]) -> String {
    let fields: BTreeSet<String> = errors
        .iter()
        .filter(|error| error_code(error) == Some(VALIDATION_ERROR))
        .filter_map(|error| error.extensions.as_ref()?.get("fields")?.as_array())
        .flatten()
        .filter_map(describe_field)
        .collect();
    if fields.is_empty() {
        "the request was not valid".to_owned()
    } else {
        let fields: Vec<String> = fields.into_iter().collect();
        format!("the request was not valid: {}", fields.join(", "))
    }
}

fn describe_field(field: &Value) -> Option<String> {
    let code = field.get("code")?.as_str().filter(|code| is_plain(code))?;
    let path = field
        .get("path")?
        .as_array()?
        .iter()
        .map(|part| match part {
            Value::String(name) => is_plain(name).then(|| name.clone()),
            Value::Number(index) => index.as_u64().map(|index| index.to_string()),
            _ => None,
        })
        .collect::<Option<Vec<String>>>()?;
    // The API names a field in its own words, and where the CLI says something
    // else the person would look for the wrong flag: the API's `name` is the
    // handle, and the `--name` it would send them to is the API's `label`. So the
    // field is named as the CLI names it, and without the `input` wrapper, which is
    // the API's and not anything a person typed.
    let path: Vec<String> = path
        .into_iter()
        .skip_while(|part| part == "input")
        .map(|part| cli_field_name(&part))
        .collect();
    // A refusal of the request as a whole has no field to name.
    Some(if path.is_empty() {
        code.to_owned()
    } else {
        format!("{} ({code})", path.join("."))
    })
}

/// What the CLI calls a field the API names `api_name`, where it is not the same:
/// the API's `label` is a name and its `name` is a handle, and it stores the
/// opposite of `ships` and spells out a weight's unit as `unitOfWeight`.
fn cli_field_name(api_name: &str) -> String {
    match api_name {
        "label" => "name",
        "name" => "handle",
        "disableShipping" => "ships",
        "unitOfWeight" => "weightUnit",
        other => other,
    }
    .to_owned()
}

/// Whether `text` is a short identifier (letters, digits, `_`, `-`, `.`), the
/// only kind of API-supplied text that is shown: a code or a field name, never a
/// sentence that could contain a value.
fn is_plain(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Whether `data` has an entry for every path in `paths`, each a field name or
/// dotted names for one inside it (`skuGroup.skus`). A path needs every name along
/// it, so it stands for its own prefixes too. A server answers with an entry for
/// each field a query selects, `null` when there is nothing, so a missing one
/// means the answer is not an answer to the query.
///
/// A path is followed through objects and stops, satisfied, at a `null`: a product
/// that is not there has no variants to be missing. An entry that is absent from
/// an object that is there is what fails, since a nullable field that was left out
/// reads the same as one that is empty, and an empty page ends a walk.
fn answers(data: &Value, paths: &[&str]) -> bool {
    // The answer itself has to be an object: only something below a root field can
    // be `null` and still count.
    data.is_object()
        && paths.iter().all(|path| {
            let mut current = data;
            for name in path.split('.') {
                match current {
                    Value::Null => return true,
                    Value::Object(members) => match members.get(name) {
                        Some(next) => current = next,
                        None => return false,
                    },
                    _ => return false,
                }
            }
            true
        })
}

/// The error for a request the subgraph says it cannot act on, when nothing in
/// the request is known to be a person's input.
fn request_refused() -> CliCoreError {
    GddyError::unexpected("the Commerce API could not act on the request")
        .with_fix(NOT_FIXABLE_BY_INPUT)
        .with_system(SYSTEM)
        .into_cli_error()
}

/// The error for a `--continue` token the subgraph will not accept. It is a
/// person's input, so it is a validation error that says what to do, and a page
/// is never silently started over from the beginning in its place.
fn bad_continue_token() -> CliCoreError {
    GddyError::validation("the --continue token was not accepted")
        .with_fix(
            "Copy the token exactly as the previous page printed it, or leave \
            --continue off to start from the first page.",
        )
        .with_system(SYSTEM)
        .into_cli_error()
}

/// What is wrong with a page that is not self-consistent, as an error that does
/// not quote the page. A caller that paged on `hasNextPage` would loop or stop
/// early on one with no cursor, and a null edge or node would drop a product
/// from the list without a word.
fn check_page(page: &product_list::ProductListSkuGroups) -> Result<()> {
    check_connection(
        page.page_info.has_next_page,
        page.page_info.end_cursor.as_deref(),
        page.edges
            .iter()
            .flatten()
            .all(|edge| edge.as_ref().is_some_and(|edge| edge.node.is_some())),
        "product",
    )
}

/// The checks on a page that are the same for every list: a next page has a way
/// to reach it, and every item listed is described. `what` names an item.
fn check_connection(
    has_next_page: bool,
    end_cursor: Option<&str>,
    all_described: bool,
    what: &str,
) -> Result<()> {
    let has_cursor = end_cursor.is_some_and(|cursor| !cursor.trim().is_empty());
    if has_next_page && !has_cursor {
        return Err(malformed(
            "it said there was a next page but gave no way to reach it",
        ));
    }
    if !all_described {
        return Err(malformed(&format!(
            "it listed a {what} without describing it"
        )));
    }
    Ok(())
}

/// An answer from the Commerce API that cannot be used, with what is wrong
/// described by gddy and never quoted from the answer.
fn malformed(what: &str) -> CliCoreError {
    GddyError::unexpected(format!(
        "the Commerce API sent an answer that cannot be used: {what}"
    ))
    .with_fix(NOT_FIXABLE_BY_INPUT)
    .with_system(SYSTEM)
    .into_cli_error()
}

fn config_error(error: impl std::fmt::Display) -> CliCoreError {
    GddyError::config(format!("failed to set up the Commerce client: {error}"))
        .with_system(SYSTEM)
        .into_cli_error()
}

fn network_error(error: reqwest::Error) -> CliCoreError {
    GddyError::network(error.to_string())
        .with_system(SYSTEM)
        .into_cli_error()
}

#[cfg(test)]
mod tests;
