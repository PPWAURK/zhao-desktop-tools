//! The user's Anthropic API key, kept in the system's secure store (macOS Keychain, Windows
//! Credential Manager). It is never written to a file, never sent to the window, and only
//! leaves the computer in requests to the Anthropic API.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

const SERVICE: &str = "com.zhaogroupe.pptmaster";
const ACCOUNT: &str = "anthropic-api-key";
const KEY_PREFIX: &str = "sk-ant-";
const MIN_KEY_LEN: usize = 20;
const MAX_KEY_LEN: usize = 400;
/// How many trailing characters of the key are shown so the user can recognise it.
const HINT_CHARS: usize = 4;

pub trait KeyStore: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, key: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

/// What the window may know about the key: whether there is one, and its last characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyStatus {
    pub saved: bool,
    pub hint: Option<String>,
}

impl KeyStatus {
    pub fn of(key: Option<&str>) -> KeyStatus {
        KeyStatus { saved: key.is_some(), hint: key.map(hint) }
    }
}

/// Whether there is a key, without asking the secure store. Reading the store makes the system ask
/// for permission (on a Mac, the login password, again after each update of the app), so it is done
/// once, and the answer is kept in a small file beside the app's data: only "there is a key" and its
/// last characters, never the key. After that the store is read only when Claude is really used.
pub fn status(store: &dyn KeyStore, file: &Path) -> Result<KeyStatus, String> {
    if let Some(known) = fs::read_to_string(file).ok().and_then(|text| serde_json::from_str::<KeyStatus>(&text).ok()) {
        return Ok(known);
    }
    let found = KeyStatus::of(store.get()?.as_deref());
    remember(file, &found);
    Ok(found)
}

/// Keeps `status` for the next start. Failing to write it only means the store is asked again.
pub fn remember(file: &Path, status: &KeyStatus) {
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(status) {
        let _ = fs::write(file, text);
    }
}

/// "…ab12": enough to recognise the key, not enough to use it.
pub fn hint(key: &str) -> String {
    let tail: String = key.chars().rev().take(HINT_CHARS).collect::<Vec<_>>().into_iter().rev().collect();
    format!("…{tail}")
}

/// Trims the pasted text and rejects what cannot be an Anthropic API key.
pub fn clean_key(raw: &str) -> Result<String, String> {
    let key = raw.trim();
    if key.is_empty() {
        return Err("Collez votre clé API Anthropic.".to_string());
    }
    if key.chars().any(char::is_whitespace) {
        return Err("La clé ne doit contenir ni espace ni retour à la ligne.".to_string());
    }
    if !key.starts_with(KEY_PREFIX) || key.len() < MIN_KEY_LEN || key.len() > MAX_KEY_LEN {
        return Err("Ce n'est pas une clé API Anthropic : elle commence par « sk-ant- ».".to_string());
    }
    Ok(key.to_string())
}

/// The real store.
pub struct Keychain;

impl Keychain {
    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, ACCOUNT).map_err(describe)
    }
}

fn describe(e: keyring::Error) -> String {
    format!("Le trousseau du système est inaccessible : {e}")
}

impl KeyStore for Keychain {
    fn get(&self) -> Result<Option<String>, String> {
        match Keychain::entry()?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(describe(e)),
        }
    }

    fn set(&self, key: &str) -> Result<(), String> {
        Keychain::entry()?.set_password(key).map_err(describe)
    }

    fn delete(&self) -> Result<(), String> {
        match Keychain::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(describe(e)),
        }
    }
}

/// A store that lives in memory; for tests.
#[derive(Default)]
pub struct MemoryStore(Mutex<Option<String>>);

impl KeyStore for MemoryStore {
    fn get(&self) -> Result<Option<String>, String> {
        Ok(self.0.lock().map_err(|e| e.to_string())?.clone())
    }

    fn set(&self, key: &str) -> Result<(), String> {
        *self.0.lock().map_err(|e| e.to_string())? = Some(key.to_string());
        Ok(())
    }

    fn delete(&self) -> Result<(), String> {
        *self.0.lock().map_err(|e| e.to_string())? = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";

    #[test]
    fn accepts_a_key_and_trims_the_pasted_text() {
        assert_eq!(clean_key(&format!("  {GOOD}\n")).unwrap(), GOOD);
    }

    #[test]
    fn rejects_empty_and_foreign_keys() {
        assert!(clean_key("   ").is_err());
        assert!(clean_key("sk-proj-abcdefghijklmnopqrstuvwxyz").is_err());
        assert!(clean_key("sk-ant-short").is_err());
    }

    #[test]
    fn rejects_text_with_spaces_inside() {
        assert!(clean_key("sk-ant-api03-abcdefghij klmnopqrstuvwxyz").is_err());
    }

    #[test]
    fn the_hint_shows_only_the_last_characters() {
        let shown = hint(GOOD);

        assert_eq!(shown, "…6789");
        assert!(!shown.contains("api03"));
    }

    #[test]
    fn status_never_carries_the_key() {
        let status = KeyStatus::of(Some(GOOD));

        let json = serde_json::to_string(&status).unwrap();

        assert!(status.saved);
        assert!(!json.contains("abcdefghij"), "{json}");
        assert!(!KeyStatus::of(None).saved);
    }

    /// A store that counts how often it is read.
    struct Counting(MemoryStore, std::sync::atomic::AtomicUsize);

    impl KeyStore for Counting {
        fn get(&self) -> Result<Option<String>, String> {
            self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.0.get()
        }
        fn set(&self, key: &str) -> Result<(), String> {
            self.0.set(key)
        }
        fn delete(&self) -> Result<(), String> {
            self.0.delete()
        }
    }

    fn reads(store: &Counting) -> usize {
        store.1.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[test]
    fn the_secure_store_is_read_once_then_the_status_comes_from_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key-status.json");
        let store = Counting(MemoryStore::default(), Default::default());
        store.set(GOOD).unwrap();

        let first = status(&store, &file).unwrap();
        let second = status(&store, &file).unwrap();

        assert_eq!(first, KeyStatus { saved: true, hint: Some("…6789".into()) });
        assert_eq!(second, first);
        assert_eq!(reads(&store), 1);
    }

    #[test]
    fn no_key_is_remembered_too_so_the_store_is_not_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key-status.json");
        let store = Counting(MemoryStore::default(), Default::default());

        assert!(!status(&store, &file).unwrap().saved);
        assert!(!status(&store, &file).unwrap().saved);

        assert_eq!(reads(&store), 1);
    }

    #[test]
    fn a_saved_or_deleted_key_updates_the_remembered_status() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key-status.json");
        let store = Counting(MemoryStore::default(), Default::default());

        remember(&file, &KeyStatus::of(Some(GOOD)));
        assert!(status(&store, &file).unwrap().saved);
        remember(&file, &KeyStatus::of(None));
        assert!(!status(&store, &file).unwrap().saved);

        assert_eq!(reads(&store), 0);
    }

    #[test]
    fn an_unreadable_status_file_falls_back_to_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key-status.json");
        fs::write(&file, "pas du json").unwrap();
        let store = Counting(MemoryStore::default(), Default::default());
        store.set(GOOD).unwrap();

        assert!(status(&store, &file).unwrap().saved);
        assert_eq!(reads(&store), 1);
    }

    #[test]
    fn the_remembered_status_never_holds_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key-status.json");

        remember(&file, &KeyStatus::of(Some(GOOD)));

        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("abcdefghij"), "{text}");
    }

    #[test]
    fn memory_store_round_trips_and_deletes() {
        let store = MemoryStore::default();
        assert_eq!(store.get().unwrap(), None);

        store.set(GOOD).unwrap();
        assert_eq!(store.get().unwrap().as_deref(), Some(GOOD));

        store.delete().unwrap();
        assert_eq!(store.get().unwrap(), None);
    }
}
