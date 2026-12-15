//! The template the user keeps: the deck itself, what its pages hold, and its name.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::BUILD_TIMEOUT_SECS;
use crate::agent::tools;
use crate::cancel::{CancelToken, CANCELLED};
use crate::runner::{self, run_blocking};

const TEMPLATE_FILE: &str = "template.pptx";
const CATALOG_FILE: &str = "catalog.json";
const INFO_FILE: &str = "info.json";
const MAX_TEMPLATE_BYTES: u64 = 300 * 1024 * 1024;

/// What the window shows about the template.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TemplateInfo {
    pub name: String,
    pub pages: usize,
    /// Text boxes the AI can fill, over all pages.
    pub text_boxes: usize,
}

#[derive(Debug, Clone)]
pub struct TemplateStore {
    dir: PathBuf,
}

impl TemplateStore {
    pub fn new(dir: impl Into<PathBuf>) -> TemplateStore {
        TemplateStore { dir: dir.into() }
    }

    pub fn deck(&self) -> PathBuf {
        self.dir.join(TEMPLATE_FILE)
    }

    pub fn info(&self) -> Result<Option<TemplateInfo>, String> {
        let Ok(text) = fs::read_to_string(self.dir.join(INFO_FILE)) else { return Ok(None) };
        let info = serde_json::from_str(&text).map_err(|e| format!("Les informations du modèle sont illisibles : {e}"))?;
        Ok(Some(info))
    }

    pub fn load(&self) -> Result<(PathBuf, Catalog), String> {
        let missing = || "Choisissez d'abord un modèle PowerPoint.".to_string();
        let deck = self.deck();
        if !deck.is_file() {
            return Err(missing());
        }
        let text = fs::read_to_string(self.dir.join(CATALOG_FILE)).map_err(|_| missing())?;
        Ok((deck, Catalog::parse(&text)?))
    }

    pub fn remove(&self) -> Result<(), String> {
        for name in [TEMPLATE_FILE, CATALOG_FILE, INFO_FILE] {
            match fs::remove_file(self.dir.join(name)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Impossible de retirer le modèle : {e}")),
            }
        }
        Ok(())
    }

    /// Keeps `picked` as the template: copies it, reads its pages with the script, and replaces
    /// the previous template only when all of that worked.
    pub async fn install(&self, picked: &Path, name: &str, python: &Path, tool: &Path, cancel: &CancelToken) -> Result<TemplateInfo, String> {
        let name = name.to_string();
        check_template_file(picked, &name)?;
        let (store, picked, python, tool, cancel) = (self.clone(), picked.to_path_buf(), python.to_path_buf(), tool.to_path_buf(), cancel.clone());
        run_blocking(move || store.install_blocking(&picked, &name, &python, &tool, &cancel)).await
    }

    fn install_blocking(&self, picked: &Path, name: &str, python: &Path, tool: &Path, cancel: &CancelToken) -> Result<TemplateInfo, String> {
        // Everything is prepared beside the current template and moved into place at the end.
        let incoming = self.dir.join("incoming");
        let _ = fs::remove_dir_all(&incoming);
        fs::create_dir_all(&incoming).map_err(|e| format!("Impossible de préparer le dossier du modèle : {e}"))?;
        let result = self.prepare(&incoming, picked, name, python, tool, cancel).and_then(|info| {
            for file in [TEMPLATE_FILE, CATALOG_FILE, INFO_FILE] {
                fs::rename(incoming.join(file), self.dir.join(file)).map_err(|e| format!("Impossible d'enregistrer le modèle : {e}"))?;
            }
            Ok(info)
        });
        let _ = fs::remove_dir_all(&incoming);
        result
    }

    fn prepare(&self, incoming: &Path, picked: &Path, name: &str, python: &Path, tool: &Path, cancel: &CancelToken) -> Result<TemplateInfo, String> {
        let copy = incoming.join(TEMPLATE_FILE);
        fs::copy(picked, &copy).map_err(|e| format!("Impossible de copier « {name} » : {e}"))?;
        let catalog_file = incoming.join(CATALOG_FILE);
        let args = vec!["catalog".to_string(), copy.to_string_lossy().into_owned(), catalog_file.to_string_lossy().into_owned()];
        let spec = tools::script_spec(python, tool, args, incoming, BUILD_TIMEOUT_SECS)?;
        let mut lines = Vec::new();
        match runner::run(&spec, cancel, |line| lines.push(line.to_string())) {
            Ok(()) => {}
            Err(e) if e == CANCELLED => return Err(e),
            Err(e) => return Err(lines.iter().rfind(|l| !l.trim().is_empty()).cloned().unwrap_or(e)),
        }
        let text = fs::read_to_string(&catalog_file).map_err(|e| format!("Le modèle n'a pas pu être lu : {e}"))?;
        let catalog = Catalog::parse(&text)?;
        let text_boxes = catalog.slides.iter().map(|p| p.slots.iter().filter(|s| !s.offscreen).count()).sum();
        let info = TemplateInfo { name: name.to_string(), pages: catalog.slides.len(), text_boxes };
        let json = serde_json::to_string(&info).map_err(|e| e.to_string())?;
        fs::write(incoming.join(INFO_FILE), json).map_err(|e| format!("Impossible d'enregistrer le modèle : {e}"))?;
        Ok(info)
    }
}

fn check_template_file(path: &Path, name: &str) -> Result<(), String> {
    let is_pptx = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pptx"));
    if !is_pptx {
        return Err(format!("« {name} » n'est pas un fichier .pptx."));
    }
    let meta = fs::metadata(path).map_err(|_| format!("« {name} » est introuvable."))?;
    if !meta.is_file() {
        return Err(format!("« {name} » n'est pas un fichier."));
    }
    if meta.len() > MAX_TEMPLATE_BYTES {
        return Err(format!("« {name} » est trop volumineux (maximum {} Mo).", MAX_TEMPLATE_BYTES / 1024 / 1024));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, TemplateStore) {
        let tmp = tempfile::tempdir().unwrap();
        let store = TemplateStore::new(tmp.path().join("templates"));
        fs::create_dir_all(&store.dir).unwrap();
        (tmp, store)
    }

    #[test]
    fn without_a_template_there_is_nothing_to_show_or_load() {
        let (_tmp, store) = store();
        assert_eq!(store.info().unwrap(), None);
        assert!(store.load().unwrap_err().contains("Choisissez"));
    }

    #[test]
    fn a_saved_template_loads_and_can_be_removed() {
        let (_tmp, store) = store();
        fs::write(store.deck(), b"zip").unwrap();
        fs::write(store.dir.join(CATALOG_FILE), r#"{"slides":[{"index":1,"pictures":0,"slots":[]}]}"#).unwrap();
        fs::write(store.dir.join(INFO_FILE), r#"{"name":"a.pptx","pages":1,"text_boxes":0}"#).unwrap();
        assert_eq!(store.info().unwrap().unwrap().pages, 1);
        assert_eq!(store.load().unwrap().1.slides.len(), 1);
        store.remove().unwrap();
        assert_eq!(store.info().unwrap(), None);
        store.remove().unwrap();
    }

    #[test]
    fn only_pptx_files_are_taken() {
        let (tmp, _store) = store();
        let doc = tmp.path().join("a.docx");
        fs::write(&doc, b"x").unwrap();
        assert!(check_template_file(&doc, "a.docx").unwrap_err().contains(".pptx"));
        let deck = tmp.path().join("a.PPTX");
        fs::write(&deck, b"x").unwrap();
        assert!(check_template_file(&deck, "a.PPTX").is_ok());
        assert!(check_template_file(&tmp.path().join("b.pptx"), "b.pptx").is_err());
    }
}
