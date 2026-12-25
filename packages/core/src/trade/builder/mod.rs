//! Builder fees: what an order pays the builder that routed it, the cap on each market kind, who the
//! builder shares it with, and the setting orders are routed through with what an order needs
//! approved first.

pub mod fee;
pub mod setting;
pub mod share;

pub use fee::{Builder, BuilderFee, OUTCOME_BUILDER_CAP, OverCap, PERP_BUILDER_CAP, SPOT_BUILDER_CAP};
pub use setting::{Approval, ApprovalRefused, Approved, BuilderSetting, FeeRule};
pub use share::{BadShares, MOST_SUB_BUILDERS, SubBuilder, WHOLE_FEE};
