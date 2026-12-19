//! Native launcher catalog stored in the operating-system credential store.
//!
//! Catalog entries are only user-selected launch locations. Publisher trust is
//! always reloaded from [`crate::OsTrustStore`] when an app is launched; the
//! catalog never upgrades an untrusted discovery record into a trust decision.

use std::collections::{BTreeMap, BTreeSet};

use keyring::Entry;
use mycelium_core::{artifact_sha256, PublisherTrustPin, TRUST_PIN_FORMAT};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

const SERVICE: &str = "org.mycelium.native-catalog.v0";
const INDEX_ACCOUNT: &str = "selected-apps";
const MAX_CATALOG_ENTRIES: usize = 32;
const MAX_INDEX_BYTES: usize = 4096;
const MAX_ENTRY_BYTES: usize = 2048;
pub const NATIVE_CATALOG_FORMAT: &str = "mycelium.native-catalog-entry.v0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeCatalogEntry {
    pub format: String,
    pub app_id: String,
    pub name: String,
    /// HTTPS release directory. It is a locator, not a publisher trust anchor.
    pub origin: String,
}

impl NativeCatalogEntry {
    pub fn new(
        app_id: impl Into<String>,
        name: impl Into<String>,
        origin: impl Into<String>,
    ) -> Result<Self, CatalogError> {
        let entry = Self {
            format: NATIVE_CATALOG_FORMAT.into(),
            app_id: app_id.into(),
            name: name.into(),
            origin: origin.into(),
        };
        entry.validate()?;
        Ok(entry)
    }

    pub fn validate(&self) -> Result<(), CatalogError> {
        if self.format != NATIVE_CATALOG_FORMAT {
            return Err(CatalogError::InvalidEntry(
                "unsupported catalog format".into(),
            ));
        }
        let app_pin = PublisherTrustPin {
            format: TRUST_PIN_FORMAT.into(),
            app_id: self.app_id.clone(),
            key_id: "0".repeat(64),
        };
        app_pin
            .validate()
            .map_err(|_| CatalogError::InvalidEntry("invalid app ID".into()))?;
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || self.name.chars().any(char::is_control)
        {
            return Err(CatalogError::InvalidEntry(
                "name must be 1–128 bytes and contain no control characters".into(),
            ));
        }
        let url = Url::parse(&self.origin).map_err(|_| {
            CatalogError::InvalidEntry("origin must be an absolute HTTPS directory URL".into())
        })?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || (url.path() != "/" && !url.path().ends_with('/'))
            || url.as_str() != self.origin
            || self.origin.len() > 1500
        {
            return Err(CatalogError::InvalidEntry(
                "origin must be canonical HTTPS directory URL (max 1500 bytes), without credentials, query, or fragment".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("OS credential store error: {0}")]
    Backend(String),
    #[error("invalid native catalog: {0}")]
    InvalidCatalog(String),
    #[error("invalid native catalog entry: {0}")]
    InvalidEntry(String),
    #[error("native catalog entry already exists for app `{0}`")]
    AlreadyExists(String),
    #[error("native catalog entry not found for app `{0}`")]
    NotFound(String),
    #[error("native catalog exceeds the {MAX_CATALOG_ENTRIES} entry limit")]
    TooManyEntries,
    #[error("native catalog record exceeds its credential-store size limit")]
    TooLarge,
}

/// Backend for the app-ID hash index and separately stored catalog records.
pub trait NativeCatalogBackend {
    fn read_index(&self) -> Result<Option<String>, CatalogError>;
    fn write_index(&self, value: &str) -> Result<(), CatalogError>;
    fn clear_index(&self) -> Result<(), CatalogError>;
    fn read_entry(&self, id_hash: &str) -> Result<Option<String>, CatalogError>;
    fn write_entry(&self, id_hash: &str, value: &str) -> Result<(), CatalogError>;
    fn delete_entry(&self, id_hash: &str) -> Result<(), CatalogError>;
}

/// Catalog operations over a backend. Callers must serialize mutations across
/// processes; the OS credential-store APIs do not provide portable CAS.
pub struct NativeCatalog<B> {
    backend: B,
}

impl<B: NativeCatalogBackend> NativeCatalog<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }

    pub fn list(&self) -> Result<Vec<NativeCatalogEntry>, CatalogError> {
        Ok(self.load_map()?.into_values().collect())
    }

    pub fn get(&self, app_id: &str) -> Result<Option<NativeCatalogEntry>, CatalogError> {
        Ok(self.load_map()?.remove(app_id))
    }

    pub fn add(&self, entry: NativeCatalogEntry) -> Result<(), CatalogError> {
        entry.validate()?;
        let mut map = self.load_map()?;
        if map.contains_key(&entry.app_id) {
            return Err(CatalogError::AlreadyExists(entry.app_id));
        }
        if map.len() >= MAX_CATALOG_ENTRIES {
            return Err(CatalogError::TooManyEntries);
        }
        let id_hash = catalog_id_hash(&entry.app_id);
        let serialized = serde_json::to_string(&entry)
            .map_err(|error| CatalogError::InvalidCatalog(error.to_string()))?;
        if serialized.len() > MAX_ENTRY_BYTES {
            return Err(CatalogError::TooLarge);
        }
        self.backend.write_entry(&id_hash, &serialized)?;
        map.insert(entry.app_id.clone(), entry);
        if let Err(error) = self.write_index(&map) {
            let _ = self.backend.delete_entry(&id_hash);
            return Err(error);
        }
        Ok(())
    }

    pub fn remove(&self, app_id: &str) -> Result<NativeCatalogEntry, CatalogError> {
        let mut map = self.load_map()?;
        let removed = map
            .remove(app_id)
            .ok_or_else(|| CatalogError::NotFound(app_id.to_owned()))?;
        self.write_index(&map)?;
        self.backend.delete_entry(&catalog_id_hash(app_id))?;
        Ok(removed)
    }

    fn load_map(&self) -> Result<BTreeMap<String, NativeCatalogEntry>, CatalogError> {
        let Some(serialized_index) = self.backend.read_index()? else {
            return Ok(BTreeMap::new());
        };
        if serialized_index.len() > MAX_INDEX_BYTES {
            return Err(CatalogError::TooLarge);
        }
        let ids: Vec<String> = serde_json::from_str(&serialized_index)
            .map_err(|error| CatalogError::InvalidCatalog(error.to_string()))?;
        if ids.len() > MAX_CATALOG_ENTRIES {
            return Err(CatalogError::TooManyEntries);
        }
        let mut seen = BTreeSet::new();
        let mut map = BTreeMap::new();
        for id_hash in ids {
            if !is_lowercase_sha256(&id_hash) || !seen.insert(id_hash.clone()) {
                return Err(CatalogError::InvalidCatalog(
                    "index contains an invalid or duplicate app key".into(),
                ));
            }
            let serialized_entry = self
                .backend
                .read_entry(&id_hash)?
                .ok_or_else(|| {
                    CatalogError::InvalidCatalog("index references a missing entry".into())
                })?;
            if serialized_entry.len() > MAX_ENTRY_BYTES {
                return Err(CatalogError::TooLarge);
            }
            let entry: NativeCatalogEntry = serde_json::from_str(&serialized_entry)
                .map_err(|error| CatalogError::InvalidCatalog(error.to_string()))?;
            entry.validate()?;
            if catalog_id_hash(&entry.app_id) != id_hash || map.contains_key(&entry.app_id) {
                return Err(CatalogError::InvalidCatalog(
                    "entry app ID does not match its index key or is duplicated".into(),
                ));
            }
            map.insert(entry.app_id.clone(), entry);
        }
        Ok(map)
    }

    fn write_index(
        &self,
        map: &BTreeMap<String, NativeCatalogEntry>,
    ) -> Result<(), CatalogError> {
        if map.is_empty() {
            return self.backend.clear_index();
        }
        let mut ids: Vec<String> = map.keys().map(|app_id| catalog_id_hash(app_id)).collect();
        ids.sort();
        let serialized = serde_json::to_string(&ids)
            .map_err(|error| CatalogError::InvalidCatalog(error.to_string()))?;
        if serialized.len() > MAX_INDEX_BYTES {
            return Err(CatalogError::TooLarge);
        }
        self.backend.write_index(&serialized)
    }
}

pub type OsNativeCatalog = NativeCatalog<OsNativeCatalogBackend>;

impl Default for OsNativeCatalog {
    fn default() -> Self {
        Self::new(OsNativeCatalogBackend)
    }
}

pub struct OsNativeCatalogBackend;

impl OsNativeCatalogBackend {
    fn entry(account: &str) -> Result<Entry, CatalogError> {
        Entry::new(SERVICE, account).map_err(|error| CatalogError::Backend(error.to_string()))
    }

    fn read_account(account: &str) -> Result<Option<String>, CatalogError> {
        match Self::entry(account)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(CatalogError::Backend(error.to_string())),
        }
    }

    fn write_account(account: &str, value: &str) -> Result<(), CatalogError> {
        Self::entry(account)?
            .set_password(value)
            .map_err(|error| CatalogError::Backend(error.to_string()))
    }
}

impl NativeCatalogBackend for OsNativeCatalogBackend {
    fn read_index(&self) -> Result<Option<String>, CatalogError> {
        Self::read_account(INDEX_ACCOUNT)
    }

    fn write_index(&self, value: &str) -> Result<(), CatalogError> {
        Self::write_account(INDEX_ACCOUNT, value)
    }

    fn clear_index(&self) -> Result<(), CatalogError> {
        match Self::entry(INDEX_ACCOUNT)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(CatalogError::Backend(error.to_string())),
        }
    }

    fn read_entry(&self, id_hash: &str) -> Result<Option<String>, CatalogError> {
        Self::read_account(&format!("app-{id_hash}"))
    }

    fn write_entry(&self, id_hash: &str, value: &str) -> Result<(), CatalogError> {
        Self::write_account(&format!("app-{id_hash}"), value)
    }

    fn delete_entry(&self, id_hash: &str) -> Result<(), CatalogError> {
        match Self::entry(&format!("app-{id_hash}"))?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(CatalogError::Backend(error.to_string())),
        }
    }
}

fn catalog_id_hash(app_id: &str) -> String {
    artifact_sha256(app_id.as_bytes())
}

fn is_lowercase_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct MemoryBackend(Arc<Mutex<(Option<String>, BTreeMap<String, String>)>>);

    impl NativeCatalogBackend for MemoryBackend {
        fn read_index(&self) -> Result<Option<String>, CatalogError> {
            Ok(self.0.lock().unwrap().0.clone())
        }

        fn write_index(&self, value: &str) -> Result<(), CatalogError> {
            self.0.lock().unwrap().0 = Some(value.to_owned());
            Ok(())
        }

        fn clear_index(&self) -> Result<(), CatalogError> {
            self.0.lock().unwrap().0 = None;
            Ok(())
        }

        fn read_entry(&self, id_hash: &str) -> Result<Option<String>, CatalogError> {
            Ok(self.0.lock().unwrap().1.get(id_hash).cloned())
        }

        fn write_entry(&self, id_hash: &str, value: &str) -> Result<(), CatalogError> {
            self.0
                .lock()
                .unwrap()
                .1
                .insert(id_hash.to_owned(), value.to_owned());
            Ok(())
        }

        fn delete_entry(&self, id_hash: &str) -> Result<(), CatalogError> {
            self.0.lock().unwrap().1.remove(id_hash);
            Ok(())
        }
    }

    fn entry(app_id: &str, name: &str, origin: &str) -> NativeCatalogEntry {
        NativeCatalogEntry::new(app_id, name, origin).unwrap()
    }

    #[test]
    fn catalog_roundtrips_and_does_not_overwrite_user_selection() {
        let catalog = NativeCatalog::new(MemoryBackend::default());
        let selected = entry("demo.launcher", "Demo", "https://apps.example/demo/");
        catalog.add(selected.clone()).unwrap();
        assert_eq!(catalog.list().unwrap(), vec![selected.clone()]);
        assert_eq!(catalog.get("demo.launcher").unwrap(), Some(selected));
        assert!(matches!(
            catalog.add(entry("demo.launcher", "Other", "https://other.example/")),
            Err(CatalogError::AlreadyExists(_))
        ));
        assert_eq!(catalog.list().unwrap().len(), 1);
        catalog.remove("demo.launcher").unwrap();
        assert!(catalog.list().unwrap().is_empty());
        assert!(matches!(
            catalog.remove("demo.launcher"),
            Err(CatalogError::NotFound(_))
        ));
    }

    #[test]
    fn catalog_rejects_non_https_and_noncanonical_origins() {
        for origin in [
            "http://apps.example/",
            "https://user@apps.example/",
            "https://apps.example/demo",
            "https://apps.example/?q=x",
        ] {
            assert!(
                NativeCatalogEntry::new("demo.launcher", "Demo", origin).is_err(),
                "{origin}"
            );
        }
    }

    #[test]
    fn catalog_rejects_corrupt_records_and_mismatched_app_keys() {
        let backend = MemoryBackend::default();
        let catalog = NativeCatalog::new(backend.clone());
        *backend.0.lock().unwrap().0 = Some("not json".into());
        assert!(matches!(
            catalog.list(),
            Err(CatalogError::InvalidCatalog(_))
        ));

        let wrong_entry = entry("demo.launcher", "Demo", "https://apps.example/");
        let wrong_hash = catalog_id_hash("other.app");
        backend.write_entry(&wrong_hash, &serde_json::to_string(&wrong_entry).unwrap()).unwrap();
        backend.write_index(&serde_json::to_string(&vec![wrong_hash]).unwrap()).unwrap();
        assert!(matches!(
            catalog.list(),
            Err(CatalogError::InvalidCatalog(_))
        ));
    }
}
