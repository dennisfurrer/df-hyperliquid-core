//! `setDisplayName`: the name the venue's leaderboard shows for an account.

use crate::account::{ActionKind, Signers};
use crate::utils::sign::{L1Action, Map};

/// The longest name the leaderboard takes, as `@nktkas/hyperliquid` 0.33.3 bounds it.
pub const LONGEST_DISPLAY_NAME: usize = 20;

/// A name [`SetDisplayName::new`] refused, kept as given.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a display name is 1 to {LONGEST_DISPLAY_NAME} characters, which `{0}` is not")]
pub struct BadDisplayName(pub String);

/// `setDisplayName`: `{type, displayName}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetDisplayName {
    name: String,
}

impl SetDisplayName {
    /// L1: an agent may sign it for its master.
    pub const KEY: Signers = ActionKind::SetDisplayName.signers();

    /// Shows `name`: 1 to [`LONGEST_DISPLAY_NAME`] characters.
    pub fn new(name: &str) -> Result<SetDisplayName, BadDisplayName> {
        match (1..=LONGEST_DISPLAY_NAME).contains(&name.chars().count()) {
            true => Ok(SetDisplayName { name: name.to_owned() }),
            false => Err(BadDisplayName(name.to_owned())),
        }
    }

    /// Shows the address again: sent as an empty name.
    #[must_use]
    pub const fn removed() -> SetDisplayName {
        SetDisplayName { name: String::new() }
    }
}

impl L1Action for SetDisplayName {
    fn action(&self) -> Map {
        Map::new().put("type", "setDisplayName").put("displayName", self.name.clone())
    }
}
