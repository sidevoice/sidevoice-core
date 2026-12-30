//! A node's application state over a temporary private directory.

use std::sync::Arc;

use tempfile::TempDir;

use crate::control::devices::{DeviceRegistry, NodeIdentity};
use crate::control::room::Room;
use crate::server::AppState;
use crate::storage::PrivateDir;

/// A private directory that lives as long as the returned guard.
pub(in crate::server) fn private_dir() -> (TempDir, PrivateDir) {
    let temp = tempfile::tempdir().unwrap();
    let dir = PrivateDir::open(temp.path().join("core")).unwrap();
    (temp, dir)
}

pub(in crate::server) fn app_state(dir: &PrivateDir, room: Arc<Room>, host: &str) -> Arc<AppState> {
    let identity = NodeIdentity::load_or_create(dir).unwrap();
    let registry = DeviceRegistry::load(dir.clone(), &identity.fingerprint).unwrap();
    Arc::new(AppState::new(
        dir.clone(),
        identity,
        registry,
        "fixture".to_owned(),
        host.to_owned(),
        "127.0.0.1".to_owned(),
        10829,
        room,
        ["log.2", "log.1", "log"]
            .map(|extension| dir.path().join("core").with_extension(extension))
            .to_vec(),
    ))
}

/// Host and Origin policy are read from the process environment, so a test that sets them takes the write side and
/// every test that reads them (a node over the router, a direct policy check) holds the read side meanwhile.
static ENV: std::sync::RwLock<()> = std::sync::RwLock::new(());

#[allow(dead_code, reason = "the guards are held for their lifetime only")]
pub(in crate::server) enum EnvHold {
    Shared(std::sync::RwLockReadGuard<'static, ()>),
    Exclusive(
        std::sync::RwLockWriteGuard<'static, ()>,
        Vec<(&'static str, Option<std::ffi::OsString>)>,
    ),
}

impl EnvHold {
    /// The environment as it is, unchanged by any other test while this is held.
    pub(in crate::server) fn shared() -> Self {
        Self::Shared(ENV.read().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    /// The given variables set while this is held, and restored when it drops.
    pub(in crate::server) fn exclusive(vars: &[(&'static str, &str)]) -> Self {
        let guard = ENV.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut saved = Vec::new();
        for (name, value) in vars {
            saved.push((*name, std::env::var_os(name)));
            std::env::set_var(name, value);
        }
        Self::Exclusive(guard, saved)
    }
}

impl Drop for EnvHold {
    fn drop(&mut self) {
        if let Self::Exclusive(_, saved) = self {
            for (name, value) in saved.drain(..) {
                match value {
                    Some(value) => std::env::set_var(name, value),
                    None => std::env::remove_var(name),
                }
            }
        }
    }
}
