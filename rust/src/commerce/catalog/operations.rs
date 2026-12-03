//! The typed GraphQL operations the catalog client sends. Each is a
//! `graphql_client` query checked at compile time against the vendored schema
//! (`schemas/graphql/catalog-products.graphql`, refreshed by `cargo run -p
//! generate-api-catalog`), so a renamed or removed field fails the build here
//! instead of coming back as `null` at runtime.
//!
//! Exempt from the workspace's strict style lints: the file is derive-macro
//! output, as `commerce-client`'s generated module is.

#![allow(clippy::all)]
#![allow(dead_code)]
#![allow(missing_docs)]

use graphql_client::GraphQLQuery;

/// The catalog schema's `DateTime` scalar. `graphql_client` looks for a type of
/// the same name beside each query. Nothing here needs to parse it, so it stays
/// the string the API sent.
type DateTime = String;

/// One product (`skuGroup`), by id.
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/product.graphql",
    response_derives = "Debug, Clone"
)]
pub(super) struct Product;

/// One page of products (`skuGroups`).
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/product_list.graphql",
    response_derives = "Debug, Clone"
)]
pub(super) struct ProductList;

/// Create a product (`createSkuGroup`). Its input types derive `Default`, so a
/// command sets only the fields it exposes and leaves the rest unset.
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/product_create.graphql",
    response_derives = "Debug, Clone",
    variables_derives = "Debug, Clone, Default"
)]
pub(super) struct ProductCreate;

/// Change a product's own fields (`updateSkuGroup`).
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/product_update.graphql",
    response_derives = "Debug, Clone",
    variables_derives = "Debug, Clone, Default"
)]
pub(super) struct ProductUpdate;

/// Archive a product (`archiveSkuGroup`).
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/product_archive.graphql",
    response_derives = "Debug, Clone",
    variables_derives = "Debug, Clone, Default"
)]
pub(super) struct ProductArchive;

/// One variant (`sku`), by id.
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/variant.graphql",
    response_derives = "Debug, Clone"
)]
pub(super) struct Variant;

/// One page of a product's variants (`skuGroup { skus }`).
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/variant_list.graphql",
    response_derives = "Debug, Clone"
)]
pub(super) struct VariantList;

/// Create variants (`createSkus`), up to 25 in one request and all or none.
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/variant_create.graphql",
    response_derives = "Debug, Clone",
    variables_derives = "Debug, Clone, Default"
)]
pub(super) struct VariantCreate;

/// Change a variant's own fields (`updateSku`).
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/variant_update.graphql",
    response_derives = "Debug, Clone",
    variables_derives = "Debug, Clone, Default"
)]
pub(super) struct VariantUpdate;

/// Archive a variant (`archiveSku`).
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schemas/graphql/catalog-products.graphql",
    query_path = "src/commerce/catalog/graphql/variant_archive.graphql",
    response_derives = "Debug, Clone",
    variables_derives = "Debug, Clone, Default"
)]
pub(super) struct VariantArchive;
