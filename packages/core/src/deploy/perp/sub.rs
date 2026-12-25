//! Sub-deployers: which `perpDeploy` variant another address may send for a dex ([`PerpKind`]), and
//! one address let in to or shut out of it ([`SubDeployer`]).

use crate::utils::Address;
use crate::utils::sign::Map;

/// A `perpDeploy` variant, by the key it travels under: what a
/// sub-deployer grant names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PerpKind {
    /// `registerAsset2`.
    RegisterAsset2,
    /// `registerAsset`.
    RegisterAsset,
    /// `setOracle`.
    SetOracle,
    /// `setFundingMultipliers`.
    SetFundingMultipliers,
    /// `setFundingInterestRates`.
    SetFundingInterestRates,
    /// `setFundingClamps`.
    SetFundingClamps,
    /// `haltTrading`.
    HaltTrading,
    /// `insertMarginTable`.
    InsertMarginTable,
    /// `setMarginTableIds`.
    SetMarginTableIds,
    /// `setFeeRecipient`.
    SetFeeRecipient,
    /// `setOpenInterestCaps`.
    SetOpenInterestCaps,
    /// `setSubDeployers`.
    SetSubDeployers,
    /// `setMarginModes`.
    SetMarginModes,
    /// `setDeployerFees`.
    SetDeployerFees,
    /// `setPerpAnnotation`.
    SetPerpAnnotation,
    /// `disableDex`.
    DisableDex,
    /// `setFeeTrialsDisabled`.
    SetFeeTrialsDisabled,
    /// `setFundingPremiumFormulas`.
    SetFundingPremiumFormulas,
    /// `setExternalPerpPxBounds`.
    SetExternalPerpPxBounds,
}

/// Every variant, in declaration order.
const EVERY: &[PerpKind] = &[
    PerpKind::RegisterAsset2,
    PerpKind::RegisterAsset,
    PerpKind::SetOracle,
    PerpKind::SetFundingMultipliers,
    PerpKind::SetFundingInterestRates,
    PerpKind::SetFundingClamps,
    PerpKind::HaltTrading,
    PerpKind::InsertMarginTable,
    PerpKind::SetMarginTableIds,
    PerpKind::SetFeeRecipient,
    PerpKind::SetOpenInterestCaps,
    PerpKind::SetSubDeployers,
    PerpKind::SetMarginModes,
    PerpKind::SetDeployerFees,
    PerpKind::SetPerpAnnotation,
    PerpKind::DisableDex,
    PerpKind::SetFeeTrialsDisabled,
    PerpKind::SetFundingPremiumFormulas,
    PerpKind::SetExternalPerpPxBounds,
];

impl PerpKind {
    /// Every variant.
    #[must_use]
    pub const fn all() -> &'static [PerpKind] {
        EVERY
    }

    /// The first 16 variants. [`PerpKind::all`] lists every one.
    #[deprecated(since = "1.1.0", note = "an array's length is fixed until 2.0; `PerpKind::all()` lists every variant")]
    pub const ALL: [PerpKind; 16] = [
        PerpKind::RegisterAsset2,
        PerpKind::RegisterAsset,
        PerpKind::SetOracle,
        PerpKind::SetFundingMultipliers,
        PerpKind::SetFundingInterestRates,
        PerpKind::SetFundingClamps,
        PerpKind::HaltTrading,
        PerpKind::InsertMarginTable,
        PerpKind::SetMarginTableIds,
        PerpKind::SetFeeRecipient,
        PerpKind::SetOpenInterestCaps,
        PerpKind::SetSubDeployers,
        PerpKind::SetMarginModes,
        PerpKind::SetDeployerFees,
        PerpKind::SetPerpAnnotation,
        PerpKind::DisableDex,
    ];

    /// The key sent.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            PerpKind::RegisterAsset2 => "registerAsset2",
            PerpKind::RegisterAsset => "registerAsset",
            PerpKind::SetOracle => "setOracle",
            PerpKind::SetFundingMultipliers => "setFundingMultipliers",
            PerpKind::SetFundingInterestRates => "setFundingInterestRates",
            PerpKind::SetFundingClamps => "setFundingClamps",
            PerpKind::HaltTrading => "haltTrading",
            PerpKind::InsertMarginTable => "insertMarginTable",
            PerpKind::SetMarginTableIds => "setMarginTableIds",
            PerpKind::SetFeeRecipient => "setFeeRecipient",
            PerpKind::SetOpenInterestCaps => "setOpenInterestCaps",
            PerpKind::SetSubDeployers => "setSubDeployers",
            PerpKind::SetMarginModes => "setMarginModes",
            PerpKind::SetDeployerFees => "setDeployerFees",
            PerpKind::SetPerpAnnotation => "setPerpAnnotation",
            PerpKind::DisableDex => "disableDex",
            PerpKind::SetFeeTrialsDisabled => "setFeeTrialsDisabled",
            PerpKind::SetFundingPremiumFormulas => "setFundingPremiumFormulas",
            PerpKind::SetExternalPerpPxBounds => "setExternalPerpPxBounds",
        }
    }
}

/// One address let in to (`allowed`), or shut out of, one variant on the
/// dex.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubDeployer {
    /// The `perpDeploy` variant granted or taken away.
    pub variant: PerpKind,
    /// The address the grant is for.
    pub user: Address,
    /// `true` lets the address send the variant, `false` stops it.
    pub allowed: bool,
}

impl SubDeployer {
    /// `{"variant","user","allowed"}`.
    #[must_use]
    pub fn wire(&self) -> Map {
        Map::new().put("variant", self.variant.wire()).put("user", self.user.to_hex()).put("allowed", self.allowed)
    }
}
