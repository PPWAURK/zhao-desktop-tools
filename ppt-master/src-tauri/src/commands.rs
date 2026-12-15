//! The commands the window can call.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri_plugin_dialog::DialogExt;

use tauri::path::BaseDirectory;
use tauri::{AppHandle, Emitter as _, Manager, State};

use crate::claude::{Claude, Model, DEFAULT_BASE_URL};
use crate::deck::{self, DeckRequest};
use crate::events::{Emitter, Reporter};
use crate::fill::catalog::TemplatePages;
use crate::fill::pages::{self, PageInput, PagesRequest, PolishRequest};
use crate::fill::pictures;
use crate::fill::store::{TemplateInfo, TemplateStore};
use crate::fill::{self, FillRequest};
use crate::cancel::CancelToken;
use crate::fill::catalog::Catalog;
use crate::installer::{self, Installer, Sources, Status};
use crate::jobs::Jobs;
use crate::layout::Layout;
use crate::platform;
use crate::runner::run_blocking;
use crate::sample::{self, SampleRequest};
use crate::secrets::{self, KeyStatus, KeyStore};

/// Folder inside the user's Documents where finished decks are saved.
const OUTPUT_FOLDER: &str = "PPT Master";
/// Subfolder of the output folder that holds the working folder of each deck.
const PROJECTS_FOLDER: &str = "Projets";
/// What the window calls the template that ships with the app.
const DEFAULT_TEMPLATE_NAME: &str = "Modèle par défaut";

/// The only web page the app opens.
pub const PROJECT_URL: &str = "https://github.com/hugohe3/ppt-master";
/// Where the user creates an API key.
pub const CONSOLE_KEYS_URL: &str = "https://console.anthropic.com/settings/keys";

fn layout(app: &AppHandle) -> Result<Layout, String> {
    app.path().app_local_data_dir().map(Layout::new).map_err(|e| format!("Dossier de données introuvable : {e}"))
}

fn output_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .document_dir()
        .map(|dir| dir.join(OUTPUT_FOLDER))
        .map_err(|e| format!("Dossier Documents introuvable : {e}"))
}

fn reporter(app: &AppHandle) -> Reporter {
    let app = app.clone();
    Arc::new(move |event| {
        let _ = app.emit("job-event", event);
    })
}

fn sample_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let bundled = app.path().resolve("sample-project", BaseDirectory::Resource).map_err(|e| e.to_string())?;
    if bundled.join("svg_output").is_dir() {
        return Ok(bundled);
    }
    // `tauri dev` runs from the source tree.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources").join("sample-project");
    if source.join("svg_output").is_dir() {
        return Ok(source);
    }
    Err("Le projet d'exemple est introuvable dans l'application.".to_string())
}

/// `path` exists and sits inside `root` (symbolic links and `..` are resolved first).
pub fn is_inside(path: &Path, root: &Path) -> bool {
    match (path.canonicalize(), root.canonicalize()) {
        (Ok(path), Ok(root)) => path.starts_with(root),
        _ => false,
    }
}

#[tauri::command]
pub async fn component_status(app: AppHandle) -> Result<Status, String> {
    let layout = layout(&app)?;
    run_blocking(move || Ok(installer::status(&layout, Sources::pinned().ok().as_ref()))).await
}

#[tauri::command]
pub async fn install_component(app: AppHandle, jobs: State<'_, Jobs>) -> Result<(), String> {
    let guard = jobs.start()?;
    let emit = Emitter::new("install", reporter(&app));
    Installer::new(layout(&app)?, Sources::pinned()?, guard.cancel.clone(), emit)?.install().await
}

/// Builds the sample deck; returns the path of the `.pptx`.
#[tauri::command]
pub async fn generate_sample(app: AppHandle, jobs: State<'_, Jobs>) -> Result<String, String> {
    let guard = jobs.start()?;
    let request = SampleRequest {
        layout: layout(&app)?,
        sources: Sources::pinned()?,
        sample_dir: sample_dir(&app)?,
        output_dir: output_dir(&app)?,
    };
    let (cancel, emit) = (guard.cancel.clone(), Emitter::new("sample", reporter(&app)));
    let deck = run_blocking(move || sample::build(&request, &cancel, &emit)).await?;
    Ok(deck.to_string_lossy().into_owned())
}

/// The user's API key, behind the system's secure store (or a stand-in in tests).
pub struct Keys(pub Arc<dyn KeyStore>);

/// Where "there is a key" is remembered, so that starting the app does not read the secure store.
fn key_status_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(layout(app)?.root().join("key-status.json"))
}

#[tauri::command]
pub fn key_status(app: AppHandle, keys: State<'_, Keys>) -> Result<KeyStatus, String> {
    secrets::status(keys.0.as_ref(), &key_status_file(&app)?)
}

/// Checks the key with Anthropic and saves it only if it works.
#[tauri::command]
pub async fn save_api_key(app: AppHandle, key: String, keys: State<'_, Keys>) -> Result<KeyStatus, String> {
    let key = secrets::clean_key(&key)?;
    Claude::new(DEFAULT_BASE_URL, &key)?.check_key_any_model().await.map_err(|e| e.message)?;
    keys.0.set(&key)?;
    let saved = KeyStatus::of(Some(&key));
    secrets::remember(&key_status_file(&app)?, &saved);
    Ok(saved)
}

#[tauri::command]
pub fn delete_api_key(app: AppHandle, keys: State<'_, Keys>) -> Result<KeyStatus, String> {
    keys.0.delete()?;
    let none = KeyStatus::of(None);
    secrets::remember(&key_status_file(&app)?, &none);
    Ok(none)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckLimits {
    max_cost_usd: f64,
    /// The most a deck made from the template may cost.
    max_fill_cost_usd: f64,
    max_brief_chars: usize,
    max_files: usize,
}

#[tauri::command]
pub fn deck_limits() -> DeckLimits {
    DeckLimits {
        max_cost_usd: deck::MAX_COST_USD,
        max_fill_cost_usd: fill::MAX_COST_USD,
        max_brief_chars: deck::MAX_BRIEF_CHARS, max_files: deck::MAX_FILES }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedFile {
    path: String,
    name: String,
}

/// The documents the user chose in the system's file picker. A deck can only be built from
/// these: the window cannot hand over a path the user never picked.
#[derive(Default)]
pub struct PickedFiles(Mutex<HashSet<PathBuf>>);

impl PickedFiles {
    fn remember(&self, paths: impl IntoIterator<Item = PathBuf>) {
        if let Ok(mut known) = self.0.lock() {
            known.extend(paths);
        }
    }

    /// The paths as `PathBuf`s, or an error if one of them was not picked by the user.
    fn only_picked(&self, paths: Vec<String>) -> Result<Vec<PathBuf>, String> {
        let known = self.0.lock().map_err(|_| "Erreur interne.".to_string())?;
        paths
            .into_iter()
            .map(PathBuf::from)
            .map(|path| {
                if known.contains(&path) {
                    Ok(path)
                } else {
                    Err("Ajoutez les documents avec le bouton « Ajouter des documents ».".to_string())
                }
            })
            .collect()
    }
}

/// A picture the user chose for a photo place: its file, and a small copy to show in the window.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedPicture {
    path: String,
    name: String,
    thumbnail: String,
}

impl PickedFiles {
    /// The picture file at `path`, if the user picked it, and it is still a usable picture.
    fn picked_picture(&self, path: &str) -> Result<PathBuf, String> {
        let known = self.0.lock().map_err(|_| "Erreur interne.".to_string())?;
        let path = PathBuf::from(path);
        if !known.contains(&path) {
            return Err("Choisissez les images avec le bouton « Choisir une image ».".to_string());
        }
        pictures::check(&path)?;
        Ok(path)
    }
}

/// Opens the system's file picker for the documents a deck can be built from.
#[tauri::command]
pub async fn pick_source_files(app: AppHandle, picked: State<'_, PickedFiles>) -> Result<Vec<PickedFile>, String> {
    let paths = run_blocking(move || {
        let picked = app
            .dialog()
            .file()
            .add_filter("Documents", &deck::SOURCE_EXTENSIONS)
            .blocking_pick_files()
            .unwrap_or_default();
        Ok(picked.into_iter().filter_map(|file| file.into_path().ok()).collect::<Vec<PathBuf>>())
    })
    .await?;
    picked.remember(paths.iter().cloned());
    Ok(paths
        .into_iter()
        .map(|path| PickedFile {
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: path.to_string_lossy().into_owned(),
        })
        .collect())
}

/// Builds the deck (or decks) with Claude; returns the paths of the `.pptx` files.
#[tauri::command]
pub async fn generate_deck(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    keys: State<'_, Keys>,
    picked: State<'_, PickedFiles>,
    brief: String,
    files: Vec<String>,
    model: String,
) -> Result<Vec<String>, String> {
    let guard = jobs.start()?;
    let api_key = keys.0.get()?.ok_or("Enregistrez d'abord votre clé API Anthropic.")?;
    let output_dir = output_dir(&app)?;
    let layout = layout(&app)?;
    let request = DeckRequest {
        python: layout.python_exe(),
        layout,
        sources: Sources::pinned()?,
        base_url: DEFAULT_BASE_URL.to_string(),
        api_key,
        model: Model::parse(&model)?,
        brief,
        files: picked.only_picked(files)?,
        projects_dir: output_dir.join(PROJECTS_FOLDER),
        output_dir,
        max_cost_usd: deck::MAX_COST_USD,
    };
    let emit = Emitter::new("deck", reporter(&app));
    let decks = deck::build(request, &guard.cancel, &emit).await?;
    Ok(decks.into_iter().map(|deck| deck.to_string_lossy().into_owned()).collect())
}

/// Where the template is kept.
fn template_store(app: &AppHandle) -> Result<TemplateStore, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| format!("Dossier de données introuvable : {e}"))?.join("template");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Impossible de créer le dossier du modèle : {e}"))?;
    Ok(TemplateStore::new(dir))
}

/// A file that ships with the app: bundled, or in the source tree under `tauri dev`.
fn bundled_resource(app: &AppHandle, file: &str, what: &str) -> Result<PathBuf, String> {
    let bundled = app.path().resolve(file, BaseDirectory::Resource).map_err(|e| e.to_string())?;
    if bundled.is_file() {
        return Ok(bundled);
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources").join(file);
    if source.is_file() {
        return Ok(source);
    }
    Err(format!("{what} est introuvable dans l'application."))
}

/// `template_tool.py`, which ships with the app.
fn template_tool(app: &AppHandle) -> Result<PathBuf, String> {
    bundled_resource(app, "template_tool.py", "L'outil de modèle")
}

/// The template the user has chosen, if any.
#[tauri::command]
pub fn template_status(app: AppHandle) -> Result<Option<TemplateInfo>, String> {
    template_store(&app)?.info()
}

/// Asks for a `.pptx` and keeps it as the template.
#[tauri::command]
pub async fn pick_template(app: AppHandle, jobs: State<'_, Jobs>) -> Result<Option<TemplateInfo>, String> {
    let guard = jobs.start()?;
    let layout = layout(&app)?;
    if !layout.python_exe().is_file() {
        return Err("Installez d'abord PPT Master : il sert à lire le modèle.".to_string());
    }
    let dialog_app = app.clone();
    let picked = run_blocking(move || {
        let file = dialog_app.dialog().file().add_filter("Présentation PowerPoint", &["pptx"]).blocking_pick_file();
        Ok(file.and_then(|f| f.into_path().ok()))
    })
    .await?;
    let Some(picked) = picked else { return Ok(None) };
    let name = picked.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "modèle.pptx".to_string());
    let info = template_store(&app)?.install(&picked, &name, &layout.python_exe(), &template_tool(&app)?, &guard.cancel).await?;
    Ok(Some(info))
}

/// Keeps the template that ships with the app.
#[tauri::command]
pub async fn use_default_template(app: AppHandle, jobs: State<'_, Jobs>) -> Result<TemplateInfo, String> {
    let guard = jobs.start()?;
    let layout = layout(&app)?;
    if !layout.python_exe().is_file() {
        return Err("Installez d'abord PPT Master : il sert à lire le modèle.".to_string());
    }
    let deck = bundled_resource(&app, "default_template.pptx", "Le modèle par défaut")?;
    template_store(&app)?.install(&deck, DEFAULT_TEMPLATE_NAME, &layout.python_exe(), &template_tool(&app)?, &guard.cancel).await
}

#[tauri::command]
pub fn remove_template(app: AppHandle) -> Result<(), String> {
    template_store(&app)?.remove()
}

/// The template in use, installing the one that ships with the app when there is none.
async fn current_template(app: &AppHandle, cancel: &CancelToken) -> Result<(PathBuf, Catalog), String> {
    let store = template_store(app)?;
    let info = store.info()?;
    // A template read before the preview knew something (pictures, fonts...) is read again.
    let stale = info.is_some() && store.load().is_ok_and(|(_, catalog)| !catalog.has_preview());
    if info.is_none() || stale {
        let layout = layout(app)?;
        if !layout.python_exe().is_file() {
            // Without the components the old reading is kept: the pages work, without a full preview.
            return if info.is_some() { store.load() } else { Err("Installez d'abord PPT Master : il sert à lire le modèle.".to_string()) };
        }
        let (python, tool) = (layout.python_exe(), template_tool(app)?);
        match info.filter(|info| info.name != DEFAULT_TEMPLATE_NAME) {
            // The user's own template is read again from the copy the app keeps.
            Some(own) => {
                store.install(&store.deck(), &own.name, &python, &tool, cancel).await?;
            }
            None => {
                let deck = bundled_resource(app, "default_template.pptx", "Le modèle par défaut")?;
                store.install(&deck, DEFAULT_TEMPLATE_NAME, &python, &tool, cancel).await?;
            }
        }
    }
    store.load()
}

/// The pages of the template and the boxes of each, for filling them in by hand.
#[tauri::command]
pub async fn template_pages(app: AppHandle) -> Result<TemplatePages, String> {
    let (_, catalog) = current_template(&app, &CancelToken::default()).await?;
    Ok(catalog.template_pages())
}

/// Opens the picker for one picture (PNG, JPG or WebP) to put in a photo place; null when closed.
#[tauri::command]
pub async fn pick_picture(app: AppHandle, picked: State<'_, PickedFiles>) -> Result<Option<PickedPicture>, String> {
    let dialog_app = app.clone();
    let path = run_blocking(move || {
        let file = dialog_app.dialog().file().add_filter("Images", &pictures::EXTENSIONS).blocking_pick_file();
        Ok(file.and_then(|file| file.into_path().ok()))
    })
    .await?;
    let Some(path) = path else { return Ok(None) };
    let layout = layout(&app)?;
    if !layout.python_exe().is_file() {
        return Err("Installez d'abord PPT Master : il sert à lire les images.".to_string());
    }
    let thumbnail = pictures::thumbnail(&layout.python_exe(), &template_tool(&app)?, &layout.work_dir(), &path, &CancelToken::default()).await?;
    picked.remember([path.clone()]);
    Ok(Some(PickedPicture {
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        thumbnail,
    }))
}

/// Builds a deck from pages typed in the window, without any AI; returns the saved deck.
#[tauri::command]
pub async fn build_pages(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    picked: State<'_, PickedFiles>,
    title: String,
    mut pages: Vec<PageInput>,
) -> Result<String, String> {
    pictures::check_count(pages.iter().map(|p| p.pictures.len()).sum())?;
    for page in &mut pages {
        for path in page.pictures.values_mut() {
            *path = picked.picked_picture(path)?.to_string_lossy().into_owned();
        }
    }
    let guard = jobs.start()?;
    let (template, catalog) = current_template(&app, &guard.cancel).await?;
    let output_dir = output_dir(&app)?;
    let layout = layout(&app)?;
    let request = PagesRequest {
        python: layout.python_exe(),
        layout,
        sources: Sources::pinned()?,
        tool: template_tool(&app)?,
        template,
        catalog,
        projects_dir: output_dir.join(PROJECTS_FOLDER),
        output_dir,
        title,
        pages,
    };
    let saved = pages::build(request, &guard.cancel).await?;
    Ok(saved.to_string_lossy().into_owned())
}

/// The result of improving the wording: the pages, and what it cost.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Polished {
    pages: Vec<PageInput>,
    usage: String,
}

/// Asks Claude to improve the wording of the typed pages, one request.
#[tauri::command]
pub async fn polish_pages(app: AppHandle, jobs: State<'_, Jobs>, keys: State<'_, Keys>, pages: Vec<PageInput>) -> Result<Polished, String> {
    let guard = jobs.start()?;
    let api_key = keys.0.get()?.ok_or("Enregistrez d'abord votre clé API Anthropic.")?;
    let (_, catalog) = current_template(&app, &guard.cancel).await?;
    let model = Model::Sonnet;
    let request = PolishRequest {
        claude: Claude::new(DEFAULT_BASE_URL, &api_key)?,
        model,
        max_cost_usd: fill::MAX_COST_USD,
        catalog,
        pages,
    };
    let (pages, usage) = pages::polish(request, &guard.cancel).await?;
    Ok(Polished { pages, usage: crate::claude::describe(&usage, model) })
}

/// Fills the template with the content of the brief and the documents; returns the saved deck.
// Each argument is one named value the window sends; a command cannot take fewer.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn fill_template(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    keys: State<'_, Keys>,
    picked: State<'_, PickedFiles>,
    brief: String,
    files: Vec<String>,
    model: String,
    polish: bool,
) -> Result<Vec<String>, String> {
    let guard = jobs.start()?;
    let api_key = keys.0.get()?.ok_or("Enregistrez d'abord votre clé API Anthropic.")?;
    // Nobody has to choose a template: without one, the one that ships with the app is used.
    let (template, catalog) = current_template(&app, &guard.cancel).await?;
    let output_dir = output_dir(&app)?;
    let layout = layout(&app)?;
    let request = FillRequest {
        python: layout.python_exe(),
        layout,
        sources: Sources::pinned()?,
        tool: template_tool(&app)?,
        template,
        catalog,
        base_url: DEFAULT_BASE_URL.to_string(),
        api_key,
        model: Model::parse(&model)?,
        brief,
        files: picked.only_picked(files)?,
        projects_dir: output_dir.join(PROJECTS_FOLDER),
        output_dir,
        max_cost_usd: fill::MAX_COST_USD,
        polish,
    };
    let emit = Emitter::new("deck", reporter(&app));
    let saved = fill::fill(request, &guard.cancel, &emit).await?;
    Ok(vec![saved.to_string_lossy().into_owned()])
}

/// Opens a finished deck in PowerPoint (or whatever the system uses for `.pptx`).
#[tauri::command]
pub fn open_deck(app: AppHandle, path: String) -> Result<(), String> {
    let deck = deck_to_open(Path::new(&path), &output_dir(&app)?)?;
    platform::open_file(&deck).map_err(|e| format!("Impossible d'ouvrir la présentation : {e}"))
}

/// The real path of a finished deck: a `.pptx` file directly in the output folder. Files in the
/// working folders below it are not finished decks and are not opened from the window.
fn deck_to_open(path: &Path, output_dir: &Path) -> Result<PathBuf, String> {
    let refused = || "Ce fichier n'est pas une présentation de PPT Master.".to_string();
    let real = path.canonicalize().map_err(|_| refused())?;
    let folder = output_dir.canonicalize().map_err(|_| refused())?;
    let is_deck = real.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pptx"));
    if !is_deck || !real.is_file() || real.parent() != Some(folder.as_path()) {
        return Err(refused());
    }
    Ok(real)
}

/// The real path to show in Finder / File Explorer, if it is inside one of `roots`.
/// A folder that the system would start as a program (`.app`) is refused.
fn path_to_reveal(path: &Path, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let refused = || "Ce fichier n'est pas dans un dossier de PPT Master.".to_string();
    let real = path.canonicalize().map_err(|_| refused())?;
    let inside = roots.iter().filter_map(|root| root.canonicalize().ok()).any(|root| real.starts_with(root));
    let is_program_folder =
        real.is_dir() && real.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("app"));
    if !inside || is_program_folder {
        return Err(refused());
    }
    Ok(real)
}

#[tauri::command]
pub fn cancel_job(jobs: State<'_, Jobs>) -> bool {
    jobs.cancel()
}

/// Shows a finished deck (or PPT Master's own folder) in Finder / File Explorer.
#[tauri::command]
pub fn reveal_path(app: AppHandle, path: String) -> Result<(), String> {
    let allowed = [output_dir(&app)?, layout(&app)?.root().to_path_buf()];
    let real = path_to_reveal(Path::new(&path), &allowed)?;
    platform::reveal(&real).map_err(|e| format!("Impossible d'afficher le fichier : {e}"))
}

#[tauri::command]
pub fn open_project_page() -> Result<(), String> {
    platform::open_url(PROJECT_URL).map_err(|e| format!("Impossible d'ouvrir la page : {e}"))
}

#[tauri::command]
pub fn open_console_page() -> Result<(), String> {
    platform::open_url(CONSOLE_KEYS_URL).map_err(|e| format!("Impossible d'ouvrir la page : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_files_inside_the_root_only() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Documents/PPT Master");
        std::fs::create_dir_all(&root).unwrap();
        let inside = root.join("deck.pptx");
        std::fs::write(&inside, "x").unwrap();
        let outside = tmp.path().join("secret.txt");
        std::fs::write(&outside, "x").unwrap();

        assert!(is_inside(&inside, &root));
        assert!(!is_inside(&outside, &root));
    }

    #[test]
    fn dotdot_cannot_escape_the_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(tmp.path().join("secret.txt"), "x").unwrap();

        assert!(!is_inside(&root.join("../secret.txt"), &root));
    }

    #[test]
    fn missing_paths_are_not_inside() {
        let tmp = tempfile::tempdir().unwrap();

        assert!(!is_inside(&tmp.path().join("nothing"), tmp.path()));
    }

    #[test]
    fn only_finished_decks_in_the_output_folder_are_opened() {
        let tmp = tempfile::tempdir().unwrap();
        let output = tmp.path().join("Documents/PPT Master");
        std::fs::create_dir_all(output.join("Projets/x/exports")).unwrap();
        for file in ["Bilan.pptx", "notes.txt", "Projets/x/exports/draft.pptx"] {
            std::fs::write(output.join(file), "x").unwrap();
        }
        std::fs::write(tmp.path().join("other.pptx"), "x").unwrap();

        let opened = deck_to_open(&output.join("Bilan.pptx"), &output).unwrap();

        assert_eq!(opened, output.canonicalize().unwrap().join("Bilan.pptx"));
        assert!(deck_to_open(&output.join("notes.txt"), &output).is_err());
        assert!(deck_to_open(&output.join("Projets/x/exports/draft.pptx"), &output).is_err());
        assert!(deck_to_open(&tmp.path().join("other.pptx"), &output).is_err());
        assert!(deck_to_open(&output.join("Projets/../../other.pptx"), &output).is_err());
        assert!(deck_to_open(&output.join("absent.pptx"), &output).is_err());
    }

    #[test]
    fn reveals_only_inside_the_roots_and_never_a_program_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        std::fs::create_dir_all(root.join("Projets")).unwrap();
        std::fs::create_dir_all(root.join("Evil.app")).unwrap();
        std::fs::write(root.join("deck.pptx"), "x").unwrap();
        std::fs::write(tmp.path().join("secret.txt"), "x").unwrap();
        let roots = [root.clone()];

        assert!(path_to_reveal(&root.join("deck.pptx"), &roots).is_ok());
        assert!(path_to_reveal(&root.join("Projets"), &roots).is_ok());
        assert!(path_to_reveal(&root.join("Evil.app"), &roots).is_err());
        assert!(path_to_reveal(&tmp.path().join("secret.txt"), &roots).is_err());
        assert!(path_to_reveal(&root.join("../secret.txt"), &roots).is_err());
    }

    #[test]
    fn a_deck_can_only_be_built_from_documents_the_user_picked() {
        let picked = PickedFiles::default();
        picked.remember([PathBuf::from("/docs/a.pdf")]);

        assert_eq!(picked.only_picked(vec!["/docs/a.pdf".into()]).unwrap(), [PathBuf::from("/docs/a.pdf")]);
        assert!(picked.only_picked(vec!["/docs/a.pdf".into(), "/etc/hosts.txt".into()]).is_err());
        assert!(picked.only_picked(vec![]).unwrap().is_empty());
    }

    #[test]
    fn the_key_page_is_anthropics_console() {
        assert_eq!(CONSOLE_KEYS_URL, "https://console.anthropic.com/settings/keys");
    }

    #[test]
    fn the_project_page_is_the_official_repository() {
        assert_eq!(PROJECT_URL, "https://github.com/hugohe3/ppt-master");
    }
}
