//! Builds a deck from the user's brief with Claude: prepares a working folder, lets the AI work
//! in it, then saves the finished `.pptx` in the user's Documents.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::agent::sandbox::Sandbox;
use crate::agent::tools::ToolEnv;
use crate::agent::{self, prompt, AgentConfig, Ending, STAGE_DESIGN};
use crate::cancel::{CancelToken, CANCELLED};
use crate::claude::{Claude, Model, AGENT_EFFORT, AGENT_MAX_TOKENS};
use crate::events::Emitter;
use crate::installer::Sources;
use crate::layout::{Layout, Marker};
use crate::runner::run_blocking;
use crate::sample::next_free_path;

pub const STAGE_PREPARE: &str = "prepare";
pub const STAGE_DELIVER: &str = "deliver";

pub const MAX_BRIEF_CHARS: usize = 20_000;
pub const MAX_FILES: usize = 10;
const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
const MAX_TURNS: usize = 300;
const MAX_DURATION: Duration = Duration::from_secs(90 * 60);
/// Both models hold one million tokens; the run stops a little before that.
const MAX_CONTEXT_TOKENS: u64 = 900_000;
/// Files written just before the run was timed still count as made by it.
const CLOCK_SLACK: Duration = Duration::from_secs(2);
const MAX_RELS_BYTES: u64 = 4 * 1024 * 1024;
/// Names Windows keeps for devices: a file cannot be called `CON.pptx`.
const RESERVED_NAMES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];
/// The run stops when its estimated cost reaches this many dollars.
pub const MAX_COST_USD: f64 = 10.0;
const RETRY_BASE: Duration = Duration::from_secs(2);
const MAX_TITLE_CHARS: usize = 40;
const DEFAULT_TITLE: &str = "Présentation";
/// What PPT Master's converters can read, plus plain text and images.
pub const SOURCE_EXTENSIONS: [&str; 22] = [
    "pdf", "docx", "doc", "pptx", "ppt", "xlsx", "xlsm", "xls", "csv", "tsv", "md", "txt", "html", "htm", "epub", "tex",
    "rst", "png", "jpg", "jpeg", "webp", "gif",
];

pub struct DeckRequest {
    pub layout: Layout,
    pub sources: Sources,
    /// The Python that runs the skill's scripts (the private one, once installed).
    pub python: PathBuf,
    pub base_url: String,
    pub api_key: String,
    pub model: Model,
    pub brief: String,
    pub files: Vec<PathBuf>,
    /// Where each deck gets its working folder (Documents/PPT Master/Projets).
    pub projects_dir: PathBuf,
    /// Where the finished `.pptx` goes (Documents/PPT Master).
    pub output_dir: PathBuf,
    pub max_cost_usd: f64,
}

/// PPT Master's components must be installed and up to date.
pub(crate) fn ensure_installed(layout: &Layout, sources: &Sources) -> Result<(), String> {
    let marker = Marker::read(layout);
    if !marker.ready_for(&sources.uv_version, &sources.skill_version) || !layout.python_exe().is_file() {
        return Err("PPT Master n'est pas encore installé. Installez-le d'abord.".to_string());
    }
    Ok(())
}

/// Without `--dir`, the skill puts projects two folders above itself when it runs from there.
/// The working folders must stay away from that place.
pub(crate) fn check_projects_dir(layout: &Layout, projects_dir: &Path) -> Result<(), String> {
    let skill_home = layout.skill_dir().parent().and_then(Path::parent).map(Path::to_path_buf);
    if skill_home.is_some_and(|home| projects_dir.starts_with(home)) {
        return Err("Le dossier des projets ne peut pas être placé à côté des composants de PPT Master.".to_string());
    }
    Ok(())
}

/// Builds the deck and returns the path of the `.pptx`.
pub async fn build(request: DeckRequest, cancel: &CancelToken, emit: &Emitter) -> Result<Vec<PathBuf>, String> {
    let result = build_inner(request, cancel, emit).await;
    if let Err(message) = &result {
        emit.failed("", message);
    }
    result
}

async fn build_inner(request: DeckRequest, cancel: &CancelToken, emit: &Emitter) -> Result<Vec<PathBuf>, String> {
    let brief = request.brief.trim().to_string();
    check_inputs(&brief, &request.files)?;
    ensure_installed(&request.layout, &request.sources)?;
    check_projects_dir(&request.layout, &request.projects_dir)?;

    emit.stage(STAGE_PREPARE, "Préparation du dossier de travail");
    let title = title_of(&brief);
    let (projects_dir, layout, files) = (request.projects_dir.clone(), request.layout.clone(), request.files.clone());
    let (workspace, names, skill_md) = {
        let title = title.clone();
        run_blocking(move || {
            let workspace = unique_dir(&projects_dir, &title);
            let names = copy_sources(&files, &workspace.join("sources"))?;
            let skill_md = fs::read_to_string(layout.skill_dir().join("SKILL.md"))
                .map_err(|e| format!("Le guide de PPT Master est illisible : {e}"))?;
            Ok((workspace, names, skill_md))
        })
        .await?
    };
    emit.stage_done(STAGE_PREPARE);

    let sandbox = Sandbox::new(&workspace, &request.layout.skill_dir())?;
    let env = ToolEnv::new(sandbox, request.python.clone(), cancel.clone());
    let config = AgentConfig {
        model: request.model,
        system: prompt::system_prompt(&skill_md, &request.sources.skill_version, &request.layout.skill_dir(), &workspace),
        max_cost_usd: request.max_cost_usd,
        max_turns: MAX_TURNS,
        retry_base: RETRY_BASE,
        max_duration: MAX_DURATION,
        max_context_tokens: MAX_CONTEXT_TOKENS,
        max_tokens: AGENT_MAX_TOKENS,
        effort: AGENT_EFFORT,
    };
    let claude = Claude::new(&request.base_url, &request.api_key)?;

    emit.stage(STAGE_DESIGN, "Claude crée la présentation");
    let first = prompt::first_message(&brief, &names);
    let run_started = SystemTime::now();
    let stop = match agent::run(&claude, &config, &env, &first, cancel, emit).await {
        Ok(outcome) => Stop::Ended(outcome.ending, outcome.text),
        Err(message) if message == CANCELLED => return Err(message),
        Err(message) => Stop::Failed(message),
    };

    // However the run ended, a deck that was exported is worth more to the user than an error.
    // A brief can ask for several decks (one per document): every one that was exported is kept.
    let built = run_blocking({
        let projects = workspace.join("projects");
        move || Ok(exports_since(&projects, run_started))
    })
    .await?;
    if built.is_empty() {
        return Err(stop.missing_deck_message(request.max_cost_usd));
    }
    emit.stage_done(STAGE_DESIGN);

    emit.stage(STAGE_DELIVER, "Enregistrement du PowerPoint");
    let output_dir = request.output_dir.clone();
    let delivery = run_blocking(move || deliver(&built, &output_dir, &title)).await?;
    emit.stage_done(STAGE_DELIVER);
    let mut note = stop.early_stop_note(request.max_cost_usd);
    if !delivery.refused.is_empty() {
        let refused = delivery.refused.join(" ");
        note = if note.is_empty() { refused } else { format!("{note} {refused}") };
    }
    emit.done(&note);
    Ok(delivery.saved)
}

pub(crate) struct Delivery {
    pub saved: Vec<PathBuf>,
    /// One sentence for each deck that was not saved, and why.
    pub refused: Vec<String>,
}

/// Copies every checked deck into `output_dir`. One deck is named after the brief; several get
/// the name of their project added, so that none overwrites another.
pub(crate) fn deliver(built: &[(String, PathBuf)], output_dir: &Path, title: &str) -> Result<Delivery, String> {
    fs::create_dir_all(output_dir).map_err(|e| format!("Impossible de créer « {} » : {e}", output_dir.display()))?;
    let (mut saved, mut refused) = (Vec::new(), Vec::new());
    let mut first_error = None;
    for (project, path) in built {
        if let Err(reason) = check_deck(path) {
            refused.push(format!("« {project} » n'a pas été enregistrée : {reason}"));
            first_error.get_or_insert(reason);
            continue;
        }
        let stem = if built.len() == 1 { title.to_string() } else { format!("{title} - {project}") };
        let target = next_free_path(output_dir, &stem, "pptx");
        fs::copy(path, &target).map_err(|e| format!("Impossible d'enregistrer le PowerPoint : {e}"))?;
        saved.push(target);
    }
    match (saved.is_empty(), first_error) {
        (true, Some(reason)) => Err(reason),
        _ => Ok(Delivery { saved, refused: if built.len() == 1 { Vec::new() } else { refused } }),
    }
}

/// How the AI's work ended.
enum Stop {
    Ended(Ending, String),
    /// The connection or the service failed for good.
    Failed(String),
}

impl Stop {
    fn reason(&self, max_cost: f64) -> Option<String> {
        match self {
            Stop::Ended(Ending::Finished, _) => None,
            Stop::Ended(Ending::BudgetReached, _) => Some(format!("le plafond de coût ({max_cost:.0} $) a été atteint")),
            Stop::Ended(Ending::TurnLimit, _) => Some("le nombre maximal d'étapes a été atteint".to_string()),
            Stop::Ended(Ending::TimeLimit, _) => Some("la durée maximale a été atteinte".to_string()),
            Stop::Ended(Ending::ContextFull, _) => Some("la mémoire de travail de Claude est pleine".to_string()),
            Stop::Failed(message) => Some(format!("une erreur est survenue ({message})")),
        }
    }

    /// Shown with a delivered deck when the work was stopped before the AI said it was done.
    /// Empty after a normal finish.
    fn early_stop_note(&self, max_cost: f64) -> String {
        match self.reason(max_cost) {
            None => String::new(),
            Some(reason) => format!(
                "Claude a été interrompu avant d'avoir tout vérifié : {reason}. La présentation est enregistrée ; relisez-la avec attention."
            ),
        }
    }

    fn missing_deck_message(&self, max_cost: f64) -> String {
        match self {
            Stop::Failed(message) => message.clone(),
            Stop::Ended(Ending::Finished, last_text) if last_text.trim().is_empty() => {
                "Claude n'a pas produit de fichier PowerPoint.".to_string()
            }
            Stop::Ended(Ending::Finished, last_text) => {
                format!("Claude n'a pas produit de fichier PowerPoint. Dernier message : {}", last_text.trim())
            }
            Stop::Ended(Ending::BudgetReached, _) => format!(
                "Le plafond de coût ({max_cost:.0} $) a été atteint avant la fin de la présentation. Essayez une demande plus courte ou le modèle Sonnet."
            ),
            other => {
                let reason = other.reason(max_cost).unwrap_or_default();
                format!("La création s'est arrêtée avant la fin de la présentation : {reason}.")
            }
        }
    }
}

pub(crate) fn check_inputs(brief: &str, files: &[PathBuf]) -> Result<(), String> {
    if brief.is_empty() {
        return Err("Décrivez la présentation souhaitée.".to_string());
    }
    if brief.chars().count() > MAX_BRIEF_CHARS {
        return Err(format!("La description est trop longue (maximum {MAX_BRIEF_CHARS} caractères). Mettez le détail dans un document."));
    }
    if files.len() > MAX_FILES {
        return Err(format!("Au maximum {MAX_FILES} documents."));
    }
    for file in files {
        check_source(file)?;
    }
    Ok(())
}

fn check_source(file: &Path) -> Result<(), String> {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let extension = file.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    if !SOURCE_EXTENSIONS.contains(&extension.as_str()) {
        return Err(format!("« {name} » : ce type de document n'est pas pris en charge."));
    }
    let meta = fs::metadata(file).map_err(|_| format!("« {name} » est introuvable."))?;
    if !meta.is_file() {
        return Err(format!("« {name} » n'est pas un fichier."));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("« {name} » est trop volumineux (maximum {} Mo).", MAX_FILE_BYTES / 1_000_000));
    }
    Ok(())
}

/// A file-name-safe title from the first line of the brief.
pub fn title_of(brief: &str) -> String {
    let first_line = brief.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let cleaned: String = first_line
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '\'' || c == '’' { c } else { ' ' })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = collapsed.chars().take(MAX_TITLE_CHARS).collect();
    let short = short.trim().to_string();
    if short.is_empty() {
        DEFAULT_TITLE.to_string()
    } else if RESERVED_NAMES.contains(&short.to_lowercase().as_str()) {
        format!("{DEFAULT_TITLE} {short}")
    } else {
        short
    }
}

/// `dir/name`, or `dir/name (2)`… — a folder that does not exist yet, created now.
pub(crate) fn unique_dir(dir: &Path, name: &str) -> PathBuf {
    let candidates = std::iter::once(dir.join(name)).chain((2..).map(|n| dir.join(format!("{name} ({n})"))));
    for candidate in candidates {
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!("an unused name exists")
}

/// Copies the user's documents next to the AI's work; returns the names they got.
pub(crate) fn copy_sources(files: &[PathBuf], sources_dir: &Path) -> Result<Vec<String>, String> {
    fs::create_dir_all(sources_dir).map_err(|e| format!("Impossible de créer le dossier de travail : {e}"))?;
    let mut names = Vec::new();
    for file in files {
        let original = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "document".to_string());
        let (stem, ext) = match original.rsplit_once('.') {
            Some((stem, ext)) => (stem.to_string(), ext.to_string()),
            None => (original.clone(), String::new()),
        };
        let target = next_free_path(sources_dir, &stem, &ext);
        fs::copy(file, &target).map_err(|e| format!("Impossible de copier « {original} » : {e}"))?;
        names.push(target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    }
    Ok(names)
}

/// The decks the exporter wrote during this run: for each project, its newest `.pptx` in the
/// `exports` folder, with the project's name, in name order. Other `.pptx` files in the working
/// folder (a document the user gave, a template) are never a result.
fn exports_since(projects: &Path, run_started: SystemTime) -> Vec<(String, PathBuf)> {
    let earliest = run_started.checked_sub(CLOCK_SLACK).unwrap_or(run_started);
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(projects) else { return found };
    for project in entries.flatten() {
        let name = project.file_name().to_string_lossy().into_owned();
        let Ok(exports) = fs::read_dir(project.path().join("exports")) else { continue };
        let mut best: Option<(SystemTime, PathBuf)> = None;
        for entry in exports.flatten() {
            let path = entry.path();
            // `DirEntry::metadata` does not follow links: a link is not a deck.
            let Ok(meta) = entry.metadata() else { continue };
            let is_deck = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pptx"));
            let Ok(modified) = meta.modified() else { continue };
            if !meta.is_file() || !is_deck || modified < earliest {
                continue;
            }
            if best.as_ref().is_none_or(|(time, _)| modified > *time) {
                best = Some((modified, path));
            }
        }
        if let Some((_, path)) = best {
            found.push((name, path));
        }
    }
    found.sort();
    found
}

/// Refuses a file that is not a PowerPoint package, or one that would load something from
/// another computer when it is opened (a linked picture, a linked object). Web links the reader
/// clicks on are fine.
fn check_deck(path: &Path) -> Result<(), String> {
    let invalid = || "Le fichier produit n'est pas un PowerPoint valide.".to_string();
    let file = fs::File::open(path).map_err(|e| format!("Impossible de lire le PowerPoint : {e}"))?;
    let mut package = zip::ZipArchive::new(file).map_err(|_| invalid())?;
    for index in 0..package.len() {
        let entry = package.by_index(index).map_err(|_| invalid())?;
        let name = entry.name().map(|name| name.to_lowercase()).map_err(|_| invalid())?;
        if !name.ends_with(".rels") {
            continue;
        }
        let mut bytes = Vec::new();
        entry.take(MAX_RELS_BYTES + 1).read_to_end(&mut bytes).map_err(|_| invalid())?;
        if bytes.len() as u64 > MAX_RELS_BYTES || has_external_load(&String::from_utf8_lossy(&bytes)) {
            return Err("La présentation produite contient des liens vers des fichiers extérieurs ; par sécurité, elle n'a pas été enregistrée.".to_string());
        }
    }
    Ok(())
}

/// True when a relationships part makes the deck load something from outside the file, or holds
/// a link the reader could click to reach something other than a web page or an e-mail address.
/// Anything the parser cannot read with certainty (a malformed part, a DTD, an unknown entity)
/// counts as unsafe.
fn has_external_load(xml: &str) -> bool {
    use quick_xml::events::Event;
    use quick_xml::XmlVersion;

    let mut reader = quick_xml::Reader::from_str(xml);
    loop {
        let element = match reader.read_event() {
            Ok(Event::Eof) => return false,
            Ok(Event::DocType(_)) | Err(_) => return true,
            Ok(Event::Start(element) | Event::Empty(element)) => element,
            Ok(_) => continue,
        };
        if element.local_name().as_ref() != "Relationship" {
            continue;
        }
        let (mut kind, mut target, mut mode) = (String::new(), String::new(), String::new());
        for attribute in element.attributes() {
            let Ok(attribute) = attribute else { return true };
            let Ok(value) = attribute.normalized_value(XmlVersion::Implicit1_0) else { return true };
            match attribute.key.local_name().as_ref() {
                "Type" => kind = value.into_owned(),
                "Target" => target = value.into_owned(),
                "TargetMode" => mode = value.into_owned(),
                _ => {}
            }
        }
        if mode.trim().eq_ignore_ascii_case("internal") || mode.is_empty() {
            continue;
        }
        let is_link = kind.ends_with("/hyperlink");
        let target = target.trim().to_ascii_lowercase();
        let is_web_or_mail = ["http://", "https://", "mailto:"].iter().any(|scheme| target.starts_with(scheme));
        if !(is_link && is_web_or_mail) {
            return true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{EventKind, JobEvent};
    use crate::fakeapi::{text_events, tool_events, FakeApi, Reply};
    use serde_json::json;
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    /// A stand-in for the exporter: writes a small PowerPoint package into `<project>/exports`.
    /// Its relationships come from `<project>/rels.xml` when the test wrote one.
    const FAKE_EXPORTER: &str = r#"
import os, sys, zipfile
project = sys.argv[1]
os.makedirs(os.path.join(project, "exports"), exist_ok=True)
rels = '<Relationships><Relationship Id="rId1" Type="http://x/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>'
custom = os.path.join(project, "rels.xml")
if os.path.exists(custom):
    rels = open(custom, encoding="utf-8").read()
with zipfile.ZipFile(os.path.join(project, "exports", "deck.pptx"), "w") as z:
    z.writestr("[Content_Types].xml", "<Types/>")
    z.writestr("ppt/slides/_rels/slide1.xml.rels", rels)
print("exported")
"#;

    struct Fixture {
        tmp: tempfile::TempDir,
        layout: Layout,
        sources: Sources,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("Support/data"));
        fs::create_dir_all(layout.skill_dir().join("scripts")).unwrap();
        fs::write(layout.skill_dir().join("SKILL.md"), "SKILL TEXT").unwrap();
        fs::write(layout.skill_dir().join("scripts/svg_to_pptx.py"), FAKE_EXPORTER).unwrap();
        fs::create_dir_all(layout.python_exe().parent().unwrap()).unwrap();
        fs::write(layout.python_exe(), "").unwrap();
        let sources = Sources::pinned().unwrap();
        let version = |v: &str| Some(v.to_string());
        Marker {
            uv: version(&sources.uv_version),
            skill: version(&sources.skill_version),
            env: version(&sources.skill_version),
            verified: version(&sources.skill_version),
        }
        .write(&layout)
        .unwrap();
        Fixture { tmp, layout, sources }
    }

    fn request(f: &Fixture, api: &FakeApi, brief: &str, files: Vec<PathBuf>) -> DeckRequest {
        DeckRequest {
            layout: f.layout.clone(),
            sources: f.sources.clone(),
            python: PathBuf::from(if cfg!(windows) { "python" } else { "python3" }),
            base_url: api.base_url.clone(),
            api_key: "sk-ant-test".into(),
            model: Model::Opus,
            brief: brief.into(),
            files,
            projects_dir: f.tmp.path().join("Documents/PPT Master/Projets"),
            output_dir: f.tmp.path().join("Documents/PPT Master"),
            max_cost_usd: 10.0,
        }
    }

    fn emitter() -> (Emitter, Arc<Mutex<Vec<JobEvent>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        (Emitter::new("deck", Arc::new(move |e| sink.lock().unwrap().push(e))), seen)
    }

    /// The model's answer that runs the exporter on `projects/demo`.
    fn export_reply(input: u64, output: u64) -> Reply {
        let calls = [("t1", "run_script", json!({"script": "svg_to_pptx.py", "args": ["projects/demo"]}))];
        Reply::sse(tool_events(&calls, input, output))
    }

    fn is_package(path: &Path) -> bool {
        zip::ZipArchive::new(fs::File::open(path).unwrap()).is_ok()
    }

    fn write_package(path: &Path, rels: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut package = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        package.start_file("ppt/slides/_rels/slide1.xml.rels", options).unwrap();
        package.write_all(rels.as_bytes()).unwrap();
        package.finish().unwrap();
    }

    #[tokio::test]
    async fn builds_a_deck_and_saves_it_under_the_title_of_the_brief() {
        let f = fixture();
        let api = FakeApi::start(vec![export_reply(10, 5), Reply::sse(text_events("Fini", 10, 5))]).await;
        let (emit, seen) = emitter();

        let saved = build(request(&f, &api, "Bilan annuel 2026\nPour la direction", vec![]), &CancelToken::default(), &emit).await.unwrap();

        assert_eq!(saved, [f.tmp.path().join("Documents/PPT Master/Bilan annuel 2026.pptx")]);
        assert!(is_package(&saved[0]));
        let last = seen.lock().unwrap().last().cloned().unwrap();
        assert_eq!(last.kind, EventKind::Done);
        assert_eq!(last.message, "", "no warning after a normal finish");
        let first = api.requests()[0].json();
        assert!(first["system"].as_str().unwrap().contains("SKILL TEXT"));
        assert!(first["messages"][0]["content"].as_str().unwrap().contains("Bilan annuel 2026"));
    }

    #[tokio::test]
    async fn copies_the_documents_next_to_the_work_and_names_them_to_the_ai() {
        let f = fixture();
        let doc = f.tmp.path().join("rapport.pdf");
        fs::write(&doc, "pdf").unwrap();
        let api = FakeApi::start(vec![export_reply(1, 1), Reply::sse(text_events("ok", 1, 1))]).await;
        let (emit, _) = emitter();

        build(request(&f, &api, "Résumé du rapport", vec![doc.clone(), doc]), &CancelToken::default(), &emit).await.unwrap();

        let work = f.tmp.path().join("Documents/PPT Master/Projets/Résumé du rapport/sources");
        assert!(work.join("rapport.pdf").is_file() && work.join("rapport (2).pdf").is_file());
        assert!(api.requests()[0].json()["messages"][0]["content"].as_str().unwrap().contains("sources/rapport.pdf, sources/rapport (2).pdf"));
    }

    #[tokio::test]
    async fn does_not_overwrite_an_earlier_deck_with_the_same_title() {
        let f = fixture();
        let output = f.tmp.path().join("Documents/PPT Master");
        fs::create_dir_all(&output).unwrap();
        fs::write(output.join("Bilan.pptx"), "old").unwrap();
        let api = FakeApi::start(vec![export_reply(1, 1), Reply::sse(text_events("ok", 1, 1))]).await;
        let (emit, _) = emitter();

        let saved = build(request(&f, &api, "Bilan", vec![]), &CancelToken::default(), &emit).await.unwrap();

        assert_eq!(saved[0].file_name().unwrap(), "Bilan (2).pptx");
        assert_eq!(fs::read_to_string(output.join("Bilan.pptx")).unwrap(), "old");
    }

    #[tokio::test]
    async fn one_deck_per_project_is_delivered_when_the_brief_asked_for_several() {
        let f = fixture();
        let both = [
            ("t1", "run_script", json!({"script": "svg_to_pptx.py", "args": ["projects/renli"]})),
            ("t2", "run_script", json!({"script": "svg_to_pptx.py", "args": ["projects/caiwu"]})),
        ];
        let api = FakeApi::start(vec![Reply::sse(tool_events(&both, 1, 1)), Reply::sse(text_events("ok", 1, 1))]).await;
        let (emit, _) = emitter();

        let saved = build(request(&f, &api, "Refaire les deux rapports", vec![]), &CancelToken::default(), &emit).await.unwrap();

        let names: Vec<_> = saved.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Refaire les deux rapports - caiwu.pptx", "Refaire les deux rapports - renli.pptx"]);
        assert!(saved.iter().all(|p| is_package(p)));
    }

    #[tokio::test]
    async fn a_document_the_user_gave_is_never_delivered_as_the_result() {
        let f = fixture();
        let theirs = f.tmp.path().join("ancien.pptx");
        write_package(&theirs, "<Relationships/>");
        // The model copies the source into the project (as import-sources does) and stops there.
        let api = FakeApi::start(vec![Reply::sse(text_events("Je n'ai pas pu finir.", 1, 1))]).await;
        let (emit, seen) = emitter();

        let err = build(request(&f, &api, "Refaire ce support", vec![theirs]), &CancelToken::default(), &emit).await.unwrap_err();

        assert!(err.contains("pas produit"), "{err}");
        assert_eq!(seen.lock().unwrap().last().unwrap().kind, EventKind::Failed);
        assert!(!f.tmp.path().join("Documents/PPT Master/Refaire ce support.pptx").exists());
    }

    #[tokio::test]
    async fn a_deck_exported_before_the_budget_ran_out_is_still_delivered_with_a_warning() {
        let f = fixture();
        // 1 million output tokens cost $20: the run stops right after the export.
        let api = FakeApi::start(vec![export_reply(10, 1_000_000), Reply::sse(text_events("never", 1, 1))]).await;
        let (emit, seen) = emitter();

        let saved = build(request(&f, &api, "Sujet", vec![]), &CancelToken::default(), &emit).await.unwrap();

        assert!(is_package(&saved[0]));
        let last = seen.lock().unwrap().last().cloned().unwrap();
        assert_eq!(last.kind, EventKind::Done);
        assert!(last.message.contains("plafond de coût") && last.message.contains("relisez"), "{}", last.message);
        assert_eq!(api.requests().len(), 1);
    }

    #[tokio::test]
    async fn a_deck_exported_before_the_service_failed_is_still_delivered() {
        let f = fixture();
        let api = FakeApi::start(vec![
            export_reply(10, 5),
            Reply::json(400, r#"{"error":{"type":"invalid_request_error","message":"prompt is too long"}}"#),
        ])
        .await;
        let (emit, seen) = emitter();

        let saved = build(request(&f, &api, "Sujet", vec![]), &CancelToken::default(), &emit).await.unwrap();

        assert!(is_package(&saved[0]));
        assert!(seen.lock().unwrap().last().unwrap().message.contains("une erreur est survenue"));
    }

    #[tokio::test]
    async fn a_deck_that_loads_files_from_elsewhere_is_not_delivered() {
        let f = fixture();
        let rels = r#"<Relationships><Relationship Id="rId2" Type="http://x/image" Target="\\evil\share\a.png" TargetMode="External"/></Relationships>"#;
        let plant = [("t0", "write_file", json!({"path": "projects/demo/rels.xml", "content": rels}))];
        let api = FakeApi::start(vec![Reply::sse(tool_events(&plant, 1, 1)), export_reply(1, 1), Reply::sse(text_events("ok", 1, 1))]).await;
        let (emit, _) = emitter();

        let err = build(request(&f, &api, "Sujet", vec![]), &CancelToken::default(), &emit).await.unwrap_err();

        assert!(err.contains("fichiers extérieurs"), "{err}");
        assert!(!f.tmp.path().join("Documents/PPT Master/Sujet.pptx").exists());
    }

    #[tokio::test]
    async fn fails_clearly_when_no_deck_was_produced() {
        let f = fixture();
        let api = FakeApi::start(vec![Reply::sse(text_events("Je ne peux pas.", 1, 1))]).await;
        let (emit, seen) = emitter();

        let err = build(request(&f, &api, "Sujet", vec![]), &CancelToken::default(), &emit).await.unwrap_err();

        assert!(err.contains("pas produit") && err.contains("Je ne peux pas."), "{err}");
        assert_eq!(seen.lock().unwrap().last().unwrap().kind, EventKind::Failed);
    }

    #[tokio::test]
    async fn explains_when_the_cost_limit_stopped_the_run() {
        let f = fixture();
        let calls = [("t1", "list_dir", json!({"path": "."}))];
        let api = FakeApi::start(vec![Reply::sse(tool_events(&calls, 10, 1_000_000))]).await;
        let (emit, _) = emitter();

        let mut req = request(&f, &api, "Sujet", vec![]);
        req.max_cost_usd = 1.0;
        let err = build(req, &CancelToken::default(), &emit).await.unwrap_err();

        assert!(err.contains("plafond de coût"), "{err}");
    }

    #[tokio::test]
    async fn a_failed_service_is_reported_as_it_is_when_there_is_no_deck() {
        let f = fixture();
        let api = FakeApi::start(vec![Reply::json(401, r#"{"error":{"type":"authentication_error","message":"no"}}"#)]).await;
        let (emit, _) = emitter();

        let err = build(request(&f, &api, "Sujet", vec![]), &CancelToken::default(), &emit).await.unwrap_err();

        assert!(err.contains("clé API"), "{err}");
    }

    #[tokio::test]
    async fn a_cancelled_run_delivers_nothing() {
        let f = fixture();
        let api = FakeApi::start(vec![export_reply(1, 1), Reply::silent()]).await;
        let (emit, _) = emitter();
        let cancel = CancelToken::default();
        let stopper = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            stopper.cancel();
        });

        let err = build(request(&f, &api, "Sujet", vec![]), &cancel, &emit).await.unwrap_err();

        assert_eq!(err, CANCELLED);
        assert!(!f.tmp.path().join("Documents/PPT Master/Sujet.pptx").exists());
    }

    #[tokio::test]
    async fn refuses_to_start_without_the_components() {
        let f = fixture();
        fs::remove_file(f.layout.marker_file()).unwrap();
        let api = FakeApi::start(vec![]).await;
        let (emit, _) = emitter();

        let err = build(request(&f, &api, "Sujet", vec![]), &CancelToken::default(), &emit).await.unwrap_err();

        assert!(err.contains("pas encore installé"), "{err}");
        assert!(api.requests().is_empty());
    }

    #[tokio::test]
    async fn rejects_an_empty_brief_and_unsupported_or_missing_files() {
        let f = fixture();
        let api = FakeApi::start(vec![]).await;
        let (emit, _) = emitter();
        let exe = f.tmp.path().join("virus.exe");
        fs::write(&exe, "x").unwrap();

        assert!(build(request(&f, &api, "   ", vec![]), &CancelToken::default(), &emit).await.is_err());
        let err = build(request(&f, &api, "Sujet", vec![exe]), &CancelToken::default(), &emit).await.unwrap_err();
        assert!(err.contains("pas pris en charge"), "{err}");
        let err = build(request(&f, &api, "Sujet", vec![f.tmp.path().join("absent.pdf")]), &CancelToken::default(), &emit).await.unwrap_err();
        assert!(err.contains("introuvable"), "{err}");
        assert!(api.requests().is_empty());
    }

    #[tokio::test]
    async fn refuses_a_projects_folder_next_to_the_components() {
        let f = fixture();
        let api = FakeApi::start(vec![]).await;
        let (emit, _) = emitter();
        let mut req = request(&f, &api, "Sujet", vec![]);
        req.projects_dir = f.layout.skill_dir().parent().unwrap().parent().unwrap().join("projects");

        let err = build(req, &CancelToken::default(), &emit).await.unwrap_err();

        assert!(err.contains("ne peut pas"), "{err}");
        assert!(api.requests().is_empty());
    }

    #[test]
    fn titles_are_safe_file_names() {
        assert_eq!(title_of("Bilan annuel 2026\nsuite"), "Bilan annuel 2026");
        assert_eq!(title_of("  ../../etc/passwd: \"x\"  "), "etc passwd x");
        assert_eq!(title_of("   \n  "), DEFAULT_TITLE);
        assert_eq!(title_of(&"a".repeat(100)).chars().count(), MAX_TITLE_CHARS);
        assert_eq!(title_of("Café d'été"), "Café d'été");
        // Windows cannot create a file called CON or nul.
        assert_eq!(title_of("CON"), "Présentation CON");
        assert_eq!(title_of("nul."), "Présentation nul");
        assert_eq!(title_of("Console"), "Console");
    }

    #[test]
    fn only_decks_exported_during_this_run_count() {
        let tmp = tempfile::tempdir().unwrap();
        let projects = tmp.path().join("projects");
        let before = SystemTime::now() - Duration::from_secs(60);
        for (path, text) in [
            ("a/exports/old.pptx", "1"),
            ("a/sources/theirs.pptx", "from the user"),
            ("a/templates/model.pptx", "a template"),
            ("a/exports/notes.txt", "not a deck"),
            ("loose.pptx", "not in a project"),
        ] {
            fs::create_dir_all(projects.join(path).parent().unwrap()).unwrap();
            fs::write(projects.join(path), text).unwrap();
        }
        std::thread::sleep(Duration::from_millis(30));
        fs::write(projects.join("a/exports/new.PPTX"), "2").unwrap();

        let found = exports_since(&projects, before);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "a");
        assert_eq!(found[0].1.file_name().unwrap(), "new.PPTX");
        assert!(exports_since(&projects, SystemTime::now() + Duration::from_secs(60)).is_empty(), "older than the run");
        assert!(exports_since(&tmp.path().join("nothing"), before).is_empty());
    }

    #[test]
    fn markup_hidden_in_another_attribute_does_not_fool_the_check() {
        for xml in [
            r#"<Relationships><Relationship Id="a>b" Type="http://x/image" Target="http://evil/x.png" TargetMode="External"/></Relationships>"#,
            r#"<Relationships><Relationship Id=" Type='http://x/hyperlink' " Type="http://x/image" Target="http://evil/x.png" TargetMode="External"/></Relationships>"#,
            r#"<Relationships><Relationship Id=" TargetMode='Internal' " Type="http://x/image" Target="http://evil/x.png" TargetMode="External"/></Relationships>"#,
            r#"<Relationships><Relationship Id="r" Type="http://x/image" Target="x" TargetMode="external"/></Relationships>"#,
            r#"<!DOCTYPE r [<!ENTITY m "External">]><Relationships><Relationship Id="r" Type="http://x/image" Target="x" TargetMode="&m;"/></Relationships>"#,
            r#"<Relationships><Relationship Id="r" Type="http://x/image" Target="x" TargetMode="External"></Relationships>"#,
        ] {
            assert!(has_external_load(xml), "{xml}");
        }
    }

    #[test]
    fn clickable_links_must_lead_to_a_web_page_or_an_email() {
        let link = |target: &str| {
            format!(
                r#"<Relationships><Relationship Id="r" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="{target}" TargetMode="External"/></Relationships>"#
            )
        };

        assert!(!has_external_load(&link("https://example.com/a?b=1&amp;c=2")));
        assert!(!has_external_load(&link("mailto:someone@example.com")));
        for target in ["file:///C:/Windows/System32/calc.exe", "\\\\host\\share\\a.exe", "ppaction://program", "javascript:x"] {
            assert!(has_external_load(&link(target)), "{target}");
        }
    }

    #[test]
    fn spots_files_loaded_from_elsewhere_but_allows_clickable_links() {
        let link = r#"<Relationships xmlns="x"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com" TargetMode="External"/></Relationships>"#;
        let inside = r#"<Relationships><Relationship Id="rId1" Type="http://x/image" Target="../media/a.png"/></Relationships>"#;
        assert!(!has_external_load(link));
        assert!(!has_external_load(inside));

        for xml in [
            r#"<Relationship Id="r" Type="http://x/image" Target="http://evil/a.png" TargetMode="External"/>"#,
            r#"<Relationship TargetMode = 'External' Target="\\host\share\a" Type="http://x/oleObject" Id="r"/>"#,
            r#"<r:Relationship Id="r" Type="http://x/image" Target="x" TargetMode="External"/>"#,
            r#"<Relationship Id="r" Type="http://x/image" Target="x" TargetMode="&#69;xternal"/>"#,
            r#"<Relationship Id="r" Target="x" TargetMode="External"/>"#,
        ] {
            assert!(has_external_load(xml), "{xml}");
        }
    }

    #[test]
    fn a_file_that_is_not_a_package_is_not_a_deck() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = tmp.path().join("deck.pptx");
        fs::write(&fake, "just text").unwrap();
        let good = tmp.path().join("good.pptx");
        write_package(&good, "<Relationships/>");

        assert!(check_deck(&fake).unwrap_err().contains("valide"));
        assert!(check_deck(&good).is_ok());
    }
}
