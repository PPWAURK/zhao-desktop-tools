//! The pictures a person puts in the photo places of the pages: which files are accepted, and the
//! small copy the window shows. The script does the real work (cutting to the place, shrinking).

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::BUILD_TIMEOUT_SECS;
use crate::agent::tools;
use crate::cancel::{CancelToken, CANCELLED};
use crate::runner::{self, run_blocking};

pub const EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
const MAX_BYTES: u64 = 40 * 1024 * 1024;
const MAX_PER_DECK: usize = 60;

/// Whether `path` is a picture the app accepts: an existing file of a known kind, not too large.
pub fn check(path: &Path) -> Result<(), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let known = path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.iter().any(|k| e.eq_ignore_ascii_case(k)));
    if !known {
        return Err(format!("« {name} » n'est pas une image PNG, JPG ou WebP."));
    }
    let meta = fs::metadata(path).map_err(|_| format!("L'image « {name} » est introuvable : elle a peut-être été déplacée."))?;
    if !meta.is_file() {
        return Err(format!("« {name} » n'est pas un fichier."));
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("L'image « {name} » est trop lourde (maximum {} Mo).", MAX_BYTES / 1024 / 1024));
    }
    Ok(())
}

/// How many pictures one deck may hold.
pub fn check_count(count: usize) -> Result<(), String> {
    if count > MAX_PER_DECK {
        return Err(format!("Au maximum {MAX_PER_DECK} images par présentation."));
    }
    Ok(())
}

#[derive(Deserialize)]
struct Thumbnail {
    thumbnail: String,
}

/// A small copy of the picture as a data URI, read by the script (which also proves it is a picture).
pub async fn thumbnail(python: &Path, tool: &Path, work_dir: &Path, picture: &Path, cancel: &CancelToken) -> Result<String, String> {
    check(picture)?;
    let (python, tool, work_dir, picture, cancel) = (python.to_path_buf(), tool.to_path_buf(), work_dir.to_path_buf(), picture.to_path_buf(), cancel.clone());
    run_blocking(move || {
        fs::create_dir_all(&work_dir).map_err(|e| format!("Impossible de préparer le dossier de travail : {e}"))?;
        let folder = crate::deck::unique_dir(&work_dir, "image");
        fs::create_dir_all(&folder).map_err(|e| format!("Impossible de préparer le dossier de travail : {e}"))?;
        let result = read_thumbnail(&python, &tool, &folder, &picture, &cancel);
        let _ = fs::remove_dir_all(&folder);
        result
    })
    .await
}

fn read_thumbnail(python: &Path, tool: &Path, folder: &Path, picture: &Path, cancel: &CancelToken) -> Result<String, String> {
    let out: PathBuf = folder.join("thumbnail.json");
    let args = vec!["thumbnail".to_string(), picture.to_string_lossy().into_owned(), out.to_string_lossy().into_owned()];
    let spec = tools::script_spec(python, tool, args, folder, BUILD_TIMEOUT_SECS)?;
    let mut lines = Vec::new();
    match runner::run(&spec, cancel, |line| lines.push(line.to_string())) {
        Ok(()) => {}
        Err(e) if e == CANCELLED => return Err(e),
        Err(e) => return Err(lines.iter().rfind(|l| !l.trim().is_empty()).cloned().unwrap_or(e)),
    }
    let text = fs::read_to_string(&out).map_err(|e| format!("L'image n'a pas pu être lue : {e}"))?;
    serde_json::from_str::<Thumbnail>(&text).map(|t| t.thumbnail).map_err(|e| format!("L'image n'a pas pu être lue : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_small_picture_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("photo.JPG");
        fs::write(&file, b"x").unwrap();
        assert!(check(&file).is_ok());
    }

    #[test]
    fn refuses_other_kinds_of_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("notes.pdf");
        fs::write(&file, b"x").unwrap();
        assert!(check(&file).unwrap_err().contains("PNG, JPG ou WebP"));
    }

    #[test]
    fn says_when_the_picture_was_moved() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(check(&tmp.path().join("absent.png")).unwrap_err().contains("introuvable"));
    }

    #[test]
    fn refuses_a_folder_named_like_a_picture() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("album.png");
        fs::create_dir(&folder).unwrap();
        assert!(check(&folder).unwrap_err().contains("pas un fichier"));
    }

    #[test]
    fn limits_the_pictures_of_a_deck() {
        assert!(check_count(MAX_PER_DECK).is_ok());
        assert!(check_count(MAX_PER_DECK + 1).is_err());
    }
}
