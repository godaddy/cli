//! What the variant commands print. The API calls a variant a `SKU` and gives it
//! a negated shipping flag; these types use the words a merchant uses, and carry
//! only what a command shows. Prices and stock are not here: they are separate
//! parts of the catalog.

use serde::Serialize;

use crate::commerce::catalog::operations::{
    variant, variant_archive, variant_create, variant_list, variant_update,
};

/// One variant as `variant list` shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::commerce::catalog::product) struct VariantSummary {
    pub(super) id: String,
    pub(super) code: String,
    pub(super) name: String,
    pub(super) handle: String,
    pub(super) status: Option<String>,
    pub(super) weight: Option<f64>,
    pub(super) unit_of_weight: Option<String>,
    /// Whether the variant is shipped. The API stores the opposite, a flag that
    /// shipping is switched off, which reads backwards.
    pub(super) ships: Option<bool>,
    pub(super) created_at: String,
    pub(super) updated_at: String,
}

/// One variant as `variant get` shows it: the summary, the product it belongs to,
/// and what only a single variant's page carries.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::commerce::catalog::product) struct VariantDetail {
    #[serde(flatten)]
    pub(super) summary: VariantSummary,
    pub(super) product_id: Option<String>,
    pub(super) description: Option<String>,
    pub(super) archived_at: Option<String>,
}

macro_rules! summary_from {
    ($node:expr) => {
        VariantSummary {
            id: $node.id,
            code: $node.code,
            name: $node.label,
            handle: $node.name,
            status: $node.status,
            weight: $node.weight,
            unit_of_weight: $node.unit_of_weight,
            ships: $node.disable_shipping.map(|disabled| !disabled),
            created_at: $node.created_at,
            updated_at: $node.updated_at,
        }
    };
}

impl From<variant_list::VariantListSkuGroupSkusEdgesNode> for VariantSummary {
    fn from(node: variant_list::VariantListSkuGroupSkusEdgesNode) -> Self {
        summary_from!(node)
    }
}

/// `VariantDetail` from the variant each operation answers with. The operations
/// each have a type of their own for the same selection, with the same fields.
macro_rules! detail_from {
    ($($node:ty),+ $(,)?) => {$(
        impl From<$node> for VariantDetail {
            fn from(node: $node) -> Self {
                Self {
                    product_id: node.sku_group.map(|group| group.id),
                    description: node.description,
                    archived_at: node.archived_at,
                    summary: summary_from!(node),
                }
            }
        }
    )+};
}

detail_from!(
    variant::VariantSku,
    variant_create::VariantCreateCreateSkus,
    variant_update::VariantUpdateUpdateSku,
    variant_archive::VariantArchiveArchiveSku,
);
