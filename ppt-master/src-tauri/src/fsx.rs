//! File-system helpers that cope with Windows: antivirus and the search indexer can hold a file
//! for a moment, so the risky operations are retried briefly before giving up.

use std::io;
use std::path::Path;
use std::time::Duration;

const ATTEMPTS: u32 = 6;
const PAUSE: Duration = Duration::from_millis(250);

/// Runs `op` up to `ATTEMPTS` times, pausing `PAUSE` between tries. Blocking: call it off the UI thread.
pub fn retry_io<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut attempt = 1;
    loop {
        match op() {
            Ok(value) => return Ok(value),
            Err(_) if attempt < ATTEMPTS => {
                attempt += 1;
                std::thread::sleep(PAUSE);
            }
            Err(e) => return Err(e),
        }
    }
}

/// Removes a folder tree if it exists; a missing folder is not an error.
pub fn remove_dir_if_exists(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    retry_io(|| std::fs::remove_dir_all(path))
        .map_err(|e| format!("Impossible de supprimer « {} » : {e}", path.display()))
}

/// Replaces the folder `dest` with `from`, which is moved (not copied).
pub fn replace_dir(from: &Path, dest: &Path) -> Result<(), String> {
    remove_dir_if_exists(dest).map_err(|e| format!("{e} (fichier ouvert dans une autre application ?)"))?;
    retry_io(|| std::fs::rename(from, dest)).map_err(|e| format!("Impossible d'installer « {} » : {e}", dest.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn succeeds_after_a_transient_failure() {
        let calls = Cell::new(0);

        let result = retry_io(|| {
            calls.set(calls.get() + 1);
            if calls.get() < 3 {
                Err(io::Error::other("busy"))
            } else {
                Ok(calls.get())
            }
        });

        assert_eq!(result.unwrap(), 3);
    }

    #[test]
    fn gives_up_after_all_attempts() {
        let calls = Cell::new(0);

        let result: io::Result<()> = retry_io(|| {
            calls.set(calls.get() + 1);
            Err(io::Error::other("locked"))
        });

        assert!(result.is_err());
        assert_eq!(calls.get(), ATTEMPTS);
    }

    #[test]
    fn replaces_an_existing_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("new");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("a"), "new").unwrap();
        let dest = tmp.path().join("skill");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("old"), "old").unwrap();

        replace_dir(&from, &dest).unwrap();

        assert_eq!(std::fs::read_to_string(dest.join("a")).unwrap(), "new");
        assert!(!dest.join("old").exists() && !from.exists());
    }

    #[test]
    fn removing_a_missing_folder_is_not_an_error() {
        let tmp = tempfile::tempdir().unwrap();

        assert!(remove_dir_if_exists(&tmp.path().join("nothing")).is_ok());
    }
}
