#![allow(
    clippy::disallowed_methods,
    reason = "tests read the tokens they issued"
)]

use super::pairing::PairingSecrets;
use super::DeviceRegistry;
use crate::storage::PrivateDir;
use secrecy::{ExposeSecret, SecretString};

/// The fingerprint of the machine these devices are paired with.
const KEY: &str = "key";

fn registry() -> (tempfile::TempDir, DeviceRegistry) {
    let root = tempfile::tempdir().unwrap();
    let dir = PrivateDir::open(root.path().join("core")).unwrap();
    (root, DeviceRegistry::load(dir, KEY).unwrap())
}

#[test]
fn a_pairing_secret_redeems_once() {
    let mut secrets = PairingSecrets::default();
    let (secret, _) = secrets.issue();
    assert!(!secrets.redeem(&SecretString::from("unknown")));
    assert!(secrets.redeem(&secret));
    assert!(!secrets.redeem(&secret));
}

#[test]
fn only_the_newest_pairing_secrets_stay_pending() {
    let mut secrets = PairingSecrets::default();
    let issued: Vec<_> = (0..6).map(|_| secrets.issue().0).collect();
    assert!(!secrets.redeem(&issued[0]));
    assert!(issued[1..].iter().all(|secret| secrets.redeem(secret)));
}

#[test]
fn pairing_the_local_device_replaces_the_previous_one() {
    let (_root, mut registry) = registry();
    let (first, first_token, removed) = registry.pair_local(Some("  Desk \n top ")).unwrap();
    assert!(removed.is_empty());
    let (second, _, removed) = registry.pair_local(None).unwrap();
    assert_eq!(removed, vec![first]);
    assert_eq!(registry.authenticate(first_token.expose_secret()), None);
    assert_eq!(registry.revoke_local().unwrap(), vec![second]);
    assert!(registry.revoke_local().unwrap().is_empty());
}

#[test]
fn devices_persist_and_revoke_by_id() {
    let (root, mut registry) = registry();
    let (id, token, _) = registry.pair_local(Some("  Desk \n top ")).unwrap();
    let reloaded =
        DeviceRegistry::load(PrivateDir::open(root.path().join("core")).unwrap(), KEY).unwrap();
    let listing = reloaded.listing(&id);
    assert_eq!(listing["devices"][0]["name"], "Desk top");
    assert_eq!(listing["devices"][0]["kind"], "local");
    assert_eq!(listing["devices"][0]["current"], true);
    assert_eq!(
        registry.authenticate(token.expose_secret()),
        Some(id.clone())
    );
    assert!(registry.revoke(&id).unwrap());
    assert!(!registry.revoke(&id).unwrap());
    assert_eq!(registry.authenticate(token.expose_secret()), None);
}

#[test]
fn a_rename_persists_and_an_unknown_device_is_not_renamed() {
    let (root, mut registry) = registry();
    let (id, _, _) = registry.pair_local(Some("Desk")).unwrap();
    assert!(registry.rename(&id, "Studio").unwrap());
    assert!(!registry.rename("nobody", "Studio").unwrap());
    let reloaded =
        DeviceRegistry::load(PrivateDir::open(root.path().join("core")).unwrap(), KEY).unwrap();
    let listing = reloaded.listing(&id);
    assert_eq!(listing["devices"].as_array().unwrap().len(), 1);
    assert_eq!(listing["devices"][0]["name"], "Studio");
    assert_eq!(listing["devices"][0]["kind"], "local");
}

mod parity;

#[test]
fn a_removed_device_is_remembered_across_a_restart_but_only_so_many() {
    let root = tempfile::tempdir().unwrap();
    let dir = PrivateDir::open(root.path().join("core")).unwrap();
    let mut registry = DeviceRegistry::load(dir.clone(), KEY).unwrap();
    let mut tokens = Vec::new();
    for _ in 0..70 {
        let (id, token, _) = registry.pair_local(None).unwrap();
        tokens.push(token.expose_secret().to_owned());
        assert!(registry.authenticate(&tokens[tokens.len() - 1]).is_some());
        assert!(registry.revoke(&id).unwrap());
    }
    assert!(!registry.was_removed("never-paired"));
    assert!(registry.was_removed(&tokens[69]));
    assert!(registry.was_removed(&tokens[6]));
    assert!(
        !registry.was_removed(&tokens[5]),
        "the oldest are forgotten"
    );
    let reloaded = DeviceRegistry::load(dir, KEY).unwrap();
    assert!(reloaded.was_removed(&tokens[69]));
    assert!(!reloaded.was_removed(&tokens[5]));
}

#[test]
fn a_device_still_paired_is_not_a_removed_one() {
    let (_root, mut registry) = registry();
    let (_, token, _) = registry.pair_local(None).unwrap();
    assert!(!registry.was_removed(token.expose_secret()));
}
