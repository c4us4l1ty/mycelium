//! Persistent publisher trust state and native launcher catalog backed by the operating system credential store.
//!
//! The default backend uses macOS Keychain, Windows Credential Manager, or the
//! freedesktop Secret Service through the maintained `keyring` crate. The store
//! protects state from casual edits to an ordinary app data file, subject to the
//! credential store's own platform policy. It is not a hardware monotonic
//! counter: same-user malware, administrator/root access, credential-store reset
//! or restoration can still tamper with or roll back state. Callers must also
//! serialize state advances; the underlying credential APIs do not provide a
//! portable compare-and-swap operation.

mod catalog;
pub use catalog::{
    CatalogError, NativeCatalog, NativeCatalogBackend, NativeCatalogEntry, OsNativeCatalog,
    NATIVE_CATALOG_FORMAT,
};

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use keyring::Entry;
use mycelium_core::{
    advance_trust_state, artifact_sha256, PublisherPublicKey, PublisherTrustPin,
    PublisherTrustState, ReleaseError, SignedKeyTransition,
};
use thiserror::Error;

const SERVICE: &str = "org.mycelium.publisher-trust-state.v0";
const MAX_STATE_BYTES: usize = 16 * 1024;

/// Errors while loading or advancing persistent publisher trust state.
#[derive(Debug, Error)]
pub enum TrustStoreError {
    #[error("OS credential store error: {0}")]
    Backend(String),
    #[error("trust state is not initialized for app `{0}`")]
    NotInitialized(String),
    #[error("trust state is already initialized for app `{0}`")]
    AlreadyInitialized(String),
    #[error("stored trust state is invalid: {0}")]
    InvalidState(String),
    #[error("trust-state transition was rejected: {0}")]
    Release(#[from] ReleaseError),
    #[error("trust state exceeds the {MAX_STATE_BYTES} byte storage limit")]
    StateTooLarge,
}

/// A backend for compact, app-keyed trust-state records.
///
/// This trait exists to make trust-state behavior testable without requiring an
/// interactive OS credential service in CI. Production callers should use
/// [`OsTrustStore`].
pub trait TrustStateBackend {
    fn read(&self, app_id: &str) -> Result<Option<String>, TrustStoreError>;
    fn write(&self, app_id: &str, value: &str) -> Result<(), TrustStoreError>;
}

/// Trust-state operations over a supplied storage backend.
pub struct TrustStore<B> {
    backend: B,
}

impl<B: TrustStateBackend> TrustStore<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }

    /// Read and validate the current state for `app_id`.
    pub fn load(&self, app_id: &str) -> Result<Option<PublisherTrustState>, TrustStoreError> {
        let Some(serialized) = self.backend.read(app_id)? else {
            return Ok(None);
        };
        if serialized.len() > MAX_STATE_BYTES {
            return Err(TrustStoreError::StateTooLarge);
        }
        let state: PublisherTrustState = serde_json::from_str(&serialized)
            .map_err(|error| TrustStoreError::InvalidState(error.to_string()))?;
        state
            .validate()
            .map_err(|error| TrustStoreError::InvalidState(error.to_string()))?;
        if state.app_id != app_id {
            return Err(TrustStoreError::InvalidState(
                "stored app ID does not match requested app".into(),
            ));
        }
        Ok(Some(state))
    }

    /// Initialize app trust state from a previously independently verified pin.
    /// Fails if a credential is already present when the existence check runs.
    /// Callers must serialize all writes for a given app across processes.
    pub fn initialize(
        &self,
        pin: &PublisherTrustPin,
    ) -> Result<PublisherTrustState, TrustStoreError> {
        let state = PublisherTrustState::from_pin(pin)?;
        if self.backend.read(&state.app_id)?.is_some() {
            return Err(TrustStoreError::AlreadyInitialized(state.app_id));
        }
        self.write_state(&state)?;
        Ok(state)
    }

    /// Apply exactly the next publisher-authorized key transition and persist it.
    ///
    /// Callers must serialize advances for a given app. The OS credential-store
    /// API does not expose a cross-platform compare-and-swap operation.
    pub fn advance(
        &self,
        app_id: &str,
        transition: &SignedKeyTransition,
        previous_key: &PublisherPublicKey,
        next_key: &PublisherPublicKey,
    ) -> Result<PublisherTrustState, TrustStoreError> {
        let state = self
            .load(app_id)?
            .ok_or_else(|| TrustStoreError::NotInitialized(app_id.to_owned()))?;
        let next_state = advance_trust_state(&state, transition, previous_key, next_key)?;
        self.write_state(&next_state)?;
        Ok(next_state)
    }

    fn write_state(&self, state: &PublisherTrustState) -> Result<(), TrustStoreError> {
        let serialized = serde_json::to_string(state)
            .map_err(|error| TrustStoreError::InvalidState(error.to_string()))?;
        if serialized.len() > MAX_STATE_BYTES {
            return Err(TrustStoreError::StateTooLarge);
        }
        self.backend.write(&state.app_id, &serialized)
    }
}

/// The production trust store using the platform's default credential service.
pub type OsTrustStore = TrustStore<OsCredentialBackend>;

impl Default for TrustStore<OsCredentialBackend> {
    fn default() -> Self {
        Self::new(OsCredentialBackend)
    }
}

/// Backend based on Keychain, Windows Credential Manager, or Secret Service.
pub struct OsCredentialBackend;

impl TrustStateBackend for OsCredentialBackend {
    fn read(&self, app_id: &str) -> Result<Option<String>, TrustStoreError> {
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = app_id;
            return Err(TrustStoreError::Backend(
                "no OS credential-store backend is configured for this platform".into(),
            ));
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            let entry = entry_for(app_id)?;
            match entry.get_password() {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(TrustStoreError::Backend(error.to_string())),
            }
        }
    }

    fn write(&self, app_id: &str, value: &str) -> Result<(), TrustStoreError> {
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = (app_id, value);
            return Err(TrustStoreError::Backend(
                "no OS credential-store backend is configured for this platform".into(),
            ));
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            let entry = entry_for(app_id)?;
            entry
                .set_password(value)
                .map_err(|error| TrustStoreError::Backend(error.to_string()))
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn entry_for(app_id: &str) -> Result<Entry, TrustStoreError> {
    // Avoid exposing app identifiers as credential-store account names and
    // stay within platform-specific account-name limits.
    let account = format!("app-{}", artifact_sha256(app_id.as_bytes()));
    Entry::new(SERVICE, &account).map_err(|error| TrustStoreError::Backend(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use mycelium_core::{sign_key_transition, PublisherPublicKey, TRUST_PIN_FORMAT};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct MemoryBackend(Arc<Mutex<HashMap<String, String>>>);

    impl TrustStateBackend for MemoryBackend {
        fn read(&self, app_id: &str) -> Result<Option<String>, TrustStoreError> {
            Ok(self.0.lock().unwrap().get(app_id).cloned())
        }

        fn write(&self, app_id: &str, value: &str) -> Result<(), TrustStoreError> {
            self.0
                .lock()
                .unwrap()
                .insert(app_id.to_owned(), value.to_owned());
            Ok(())
        }
    }

    fn pin(key: &PublisherPublicKey) -> PublisherTrustPin {
        PublisherTrustPin {
            format: TRUST_PIN_FORMAT.into(),
            app_id: "example.app".into(),
            key_id: key.key_id.clone(),
        }
    }

    fn key(seed: u8) -> (SigningKey, PublisherPublicKey) {
        let secret = SigningKey::from_bytes(&[seed; 32]);
        let public = PublisherPublicKey::from_verifying_key(&secret.verifying_key());
        (secret, public)
    }

    #[test]
    fn initialization_is_app_bound_and_does_not_overwrite() {
        let store = TrustStore::new(MemoryBackend::default());
        let (_, current) = key(3);
        let initial = store.initialize(&pin(&current)).unwrap();
        assert_eq!(store.load("example.app").unwrap(), Some(initial));
        assert!(matches!(
            store.initialize(&pin(&current)),
            Err(TrustStoreError::AlreadyInitialized(_))
        ));
        assert!(matches!(store.load("another.app"), Ok(None)));
    }

    #[test]
    fn transition_advances_once_and_replay_fails_closed() {
        let store = TrustStore::new(MemoryBackend::default());
        let (current_secret, current) = key(4);
        let (_, next) = key(5);
        let initial = store.initialize(&pin(&current)).unwrap();
        let transition = sign_key_transition("example.app", 1, &current_secret, &next).unwrap();

        let advanced = store
            .advance("example.app", &transition, &current, &next)
            .unwrap();
        assert_eq!(advanced.sequence, initial.sequence + 1);
        assert_eq!(advanced.key_id, next.key_id);
        assert!(store
            .advance("example.app", &transition, &current, &next)
            .is_err());
        assert_eq!(store.load("example.app").unwrap(), Some(advanced));
    }

    #[test]
    fn malformed_stored_state_is_rejected() {
        let backend = MemoryBackend::default();
        backend
            .0
            .lock()
            .unwrap()
            .insert("example.app".into(), "not json".into());
        let store = TrustStore::new(backend);
        assert!(matches!(
            store.load("example.app"),
            Err(TrustStoreError::InvalidState(_))
        ));
    }
}
