//! One-time pairing secrets, held in memory only as hashes until redeemed or expired.

use std::collections::VecDeque;

use secrecy::{ExposeSecret, SecretString};

use super::{digest, now, secret};

pub(super) const PAIRING_TTL_SECONDS: i64 = 600;
const MAX_PENDING: usize = 5;

#[derive(Default)]
pub(super) struct PairingSecrets {
    pending: VecDeque<(String, i64)>,
    /// The secrets that paired a device, until they would have expired.
    used: VecDeque<(String, i64)>,
}

impl PairingSecrets {
    /// Issue a fresh secret and its expiry, dropping expired ones and keeping the newest few.
    pub(super) fn issue(&mut self) -> (SecretString, i64) {
        let at = now();
        self.pending.retain(|(_, expires)| *expires >= at);
        self.used.retain(|(_, expires)| *expires >= at);
        let value = SecretString::from(secret(16));
        let expires = at + PAIRING_TTL_SECONDS;
        #[allow(
            clippy::disallowed_methods,
            reason = "only the hash is kept; the value goes to the person who asked"
        )]
        self.pending
            .push_back((digest(value.expose_secret()), expires));
        while self.pending.len() > MAX_PENDING {
            self.pending.pop_front();
        }
        (value, expires)
    }

    /// Consume `value` if it is pending; it pairs only if it has not expired.
    pub(super) fn redeem(&mut self, value: &SecretString) -> bool {
        let hashed = hashed(value);
        let Some(index) = self.pending.iter().position(|(hash, _)| hash == &hashed) else {
            return false;
        };
        let (hash, expires) = self.pending.remove(index).expect("position exists");
        let valid = expires >= now();
        if valid {
            self.used.push_back((hash, expires));
        }
        valid
    }

    /// Whether `value` paired a device already and is still in date.
    pub(super) fn was_used(&self, value: &SecretString) -> bool {
        let hashed = hashed(value);
        let at = now();
        self.used
            .iter()
            .any(|(hash, expires)| hash == &hashed && *expires >= at)
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "compared by hash, as it was stored"
)]
fn hashed(value: &SecretString) -> String {
    digest(value.expose_secret())
}
