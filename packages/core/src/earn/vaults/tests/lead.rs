//! What a new vault is refused for, and the address in the venue's answer to one. The actions sign as the
//! SDKs do in `tests/conformance/additions.rs`, and run in the mocked journeys.

use super::*;
use crate::client::ExchangeResponse;

fn dec(text: &str) -> Dec {
    text.parse().unwrap()
}

/// 3 to 50 characters of name and 10 to 250 of description, counted as characters and not bytes, and at
/// least 100 USDC to the millionth.
#[test]
fn a_new_vault_is_held_to_what_the_venue_takes() {
    let new = |name: &str, description: &str, usdc: &str| CreateVault::new(name, description, dec(usdc), 1);
    let described = "A vault that tests things.";
    assert!(new("abc", &"x".repeat(250), "100").is_ok());
    assert!(new(&"\u{e9}".repeat(50), &"\u{e9}".repeat(10), "100.000001").is_ok());
    for name in ["ab", &"x".repeat(51)] {
        assert_eq!(new(name, described, "100"), Err(BadVault::Name(name.to_owned())));
    }
    for length in [9, 251] {
        assert_eq!(new("abc", &"x".repeat(length), "100"), Err(BadVault::Description(length)));
    }
    assert_eq!(new("abc", described, "99.99"), Err(BadVault::Initial(dec("99.99"))));
    assert!(matches!(new("abc", described, "100.0000001"), Err(BadVault::Units(_))));
}

/// The new vault's address is the answer's data; another action's answer has none. A vault is closed by
/// saying so, never by an amount that came out as nothing.
#[test]
fn a_vault_made_is_named_by_the_answer_and_closed_only_when_asked() {
    let vault = "0xdfc24b077bc1425ad1dea75bcb6f8158e10df303";
    for (answer, address) in [
        (format!(r#"{{"status":"ok","response":{{"type":"createVault","data":"{vault}"}}}}"#), Some(vault)),
        (r#"{"status":"ok","response":{"type":"default"}}"#.to_owned(), None),
    ] {
        let Ok(ExchangeResponse::Ok(accepted)) = ExchangeResponse::parse(&answer) else { panic!("{answer}") };
        assert_eq!(created(&accepted), address.map(|address| address.parse().unwrap()));
    }
    let at = vault.parse().unwrap();
    assert!(VaultDistribute::close(at).closes());
    assert!(VaultDistribute::new(at, Dec::ZERO).is_err(), "an amount of nothing is no way to ask for it");
    assert!(!VaultDistribute::new(at, dec("0.000001")).unwrap().closes());
    assert_eq!((CreateVault::KEY, VaultModify::KEY), (Signers::Main, Signers::Either));
}
