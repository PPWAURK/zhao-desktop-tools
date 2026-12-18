//! Builds the bundled sample deck with the installed skill, to prove the installation works:
//! prepare the project, finalize its SVG pages, run the quality check, export the PowerPoint.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cancel::{CancelToken, CANCELLED};
use crate::events::Emitter;
use crate::installer::Sources;
use crate::layout::{Layout, Marker};
use crate::runner::{self, Spec};

pub const STAGE_PREPARE: &str = "prepare";
pub const STAGE_FINALIZE: &str = "finalize";
pub const STAGE_CHECK: &str = "check";
pub const STAGE_EXPORT: &str = "export";

const OUTPUT_NAME: &str = "PPT Master - exemple";
/// The parts of a project the export needs; anything else in the folder is not copied.
const PROJECT_PARTS: [&str; 5] = ["svg_output", "images", "icons", "notes", "animations.json"];

/// A folder that is removed when it goes out of scope, however the build ended.
struct WorkDir(PathBuf);

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_dir_all(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| format!("Impossible de créer « {} » : {e}", to.display()))?;
    for entry in fs::read_dir(from).map_err(|e| format!("Impossible de lire « {} » : {e}", from.display()))?.flatten() {
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if source.is_dir() {
            copy_dir_all(&source, &target)?;
        } else {
            fs::copy(&source, &target).map_err(|e| format!("Impossible de copier « {} » : {e}", source.display()))?;
        }
    }
    Ok(())
}

/// Copies the needed parts of the sample project into a fresh project folder.
pub fn copy_project(sample_dir: &Path, project_dir: &Path) -> Result<(), String> {
    if !sample_dir.join("svg_output").is_dir() {
        return Err("Le projet d'exemple est introuvable dans l'application.".to_string());
    }
    for part in PROJECT_PARTS {
        let (from, to) = (sample_dir.join(part), project_dir.join(part));
        if from.is_dir() {
            copy_dir_all(&from, &to)?;
        } else if from.is_file() {
            fs::create_dir_all(project_dir).map_err(|e| e.to_string())?;
            fs::copy(&from, &to).map_err(|e| format!("Impossible de copier « {} » : {e}", from.display()))?;
        }
    }
    Ok(())
}

/// `name.ext`, or `name (2).ext`, `name (3).ext`… — the first one that does not exist yet.
pub fn next_free_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}).{ext}")))
        .find(|candidate| !candidate.exists())
        .expect("an unused name exists")
}

fn script_spec(layout: &Layout, script: &str, args: &[&str], project: &Path) -> Spec {
    Spec::new(layout.python_exe())
        .env("PYTHONUTF8", "1")
        .arg(layout.script(script))
        .arg(project)
        .args(args.iter().map(|a| a.to_string()))
}

pub struct SampleRequest {
    pub layout: Layout,
    pub sources: Sources,
    /// The sample project shipped inside the app.
    pub sample_dir: PathBuf,
    /// Where the finished `.pptx` goes (Documents/PPT Master).
    pub output_dir: PathBuf,
}

/// Builds the sample deck and returns the path of the `.pptx`. Blocking: run it off the UI thread.
pub fn build(request: &SampleRequest, cancel: &CancelToken, emit: &Emitter) -> Result<PathBuf, String> {
    let result = build_inner(request, cancel, emit);
    if let Err(message) = &result {
        // The stage that failed is the one announced last; the window keeps track of it.
        emit.failed("", if message == CANCELLED { "Annulé" } else { message });
    }
    result
}

fn build_inner(request: &SampleRequest, cancel: &CancelToken, emit: &Emitter) -> Result<PathBuf, String> {
    let SampleRequest { layout, sources, sample_dir, output_dir } = request;
    let marker = Marker::read(layout);
    if !marker.ready_for(&sources.uv_version, &sources.skill_version) || !layout.python_exe().is_file() {
        return Err("PPT Master n'est pas encore installé. Installez-le d'abord.".to_string());
    }

    emit.stage(STAGE_PREPARE, "Préparation de l'exemple");
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let work = WorkDir(layout.work_dir().join(format!("sample-{millis}")));
    let project = work.0.join("proj");
    copy_project(sample_dir, &project)?;
    emit.stage_done(STAGE_PREPARE);

    let steps = [
        (STAGE_FINALIZE, "Mise en forme des pages", script_spec(layout, "finalize_svg.py", &[], &project)),
        (
            STAGE_CHECK,
            "Contrôle qualité",
            script_spec(
                layout,
                "svg_quality_checker.py",
                &["--quick-generate", "--canonical-authoring", "--stage", "final", "--json"],
                &project,
            ),
        ),
    ];
    for (stage, label, spec) in steps {
        emit.stage(stage, label);
        runner::run(&spec, cancel, |line| emit.log(stage, line))?;
        emit.stage_done(stage);
    }

    emit.stage(STAGE_EXPORT, "Création du PowerPoint");
    let built = work.0.join("out").join("deck.pptx");
    let export = script_spec(layout, "svg_to_pptx.py", &["--quick-generate", "-o"], &project).arg(&built);
    runner::run(&export, cancel, |line| emit.log(STAGE_EXPORT, line))?;
    if !built.is_file() {
        return Err("Le PowerPoint n'a pas été créé.".to_string());
    }

    fs::create_dir_all(output_dir).map_err(|e| format!("Impossible de créer « {} » : {e}", output_dir.display()))?;
    let target = next_free_path(output_dir, OUTPUT_NAME, "pptx");
    fs::copy(&built, &target).map_err(|e| format!("Impossible d'enregistrer le PowerPoint : {e}"))?;
    emit.stage_done(STAGE_EXPORT);
    emit.done(&format!("Exemple créé : {}", target.file_name().unwrap_or_default().to_string_lossy()));
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn copies_only_the_parts_the_export_needs() {
        let tmp = tempfile::tempdir().unwrap();
        let sample = tmp.path().join("sample");
        write(&sample.join("svg_output/01.svg"), "<svg/>");
        write(&sample.join("images/a.png"), "png");
        write(&sample.join("animations.json"), "{}");
        write(&sample.join("LICENSE"), "MIT");
        write(&sample.join("NOTICE.md"), "notice");
        write(&sample.join("exports/old.pptx"), "old");
        let project = tmp.path().join("proj");

        copy_project(&sample, &project).unwrap();

        assert!(project.join("svg_output/01.svg").is_file());
        assert!(project.join("images/a.png").is_file());
        assert!(project.join("animations.json").is_file());
        assert!(!project.join("LICENSE").exists() && !project.join("NOTICE.md").exists());
        assert!(!project.join("exports").exists());
    }

    #[test]
    fn refuses_a_sample_without_pages() {
        let tmp = tempfile::tempdir().unwrap();

        let err = copy_project(tmp.path(), &tmp.path().join("proj")).unwrap_err();

        assert!(err.contains("introuvable"));
    }

    #[test]
    fn picks_the_first_unused_file_name() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(next_free_path(tmp.path(), "deck", "pptx"), tmp.path().join("deck.pptx"));

        write(&tmp.path().join("deck.pptx"), "1");
        assert_eq!(next_free_path(tmp.path(), "deck", "pptx"), tmp.path().join("deck (2).pptx"));

        write(&tmp.path().join("deck (2).pptx"), "2");
        assert_eq!(next_free_path(tmp.path(), "deck", "pptx"), tmp.path().join("deck (3).pptx"));
    }

    #[cfg(unix)]
    mod with_fake_install {
        use super::*;
        use crate::events::{EventKind, JobEvent, Reporter};
        use crate::installer::Installer;
        use crate::testkit::{fake_skill_zip, fake_skill_zip_with, fixture};
        use std::sync::{Arc, Mutex};

        fn recorder() -> (Reporter, Arc<Mutex<Vec<JobEvent>>>) {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let sink = seen.clone();
            (Arc::new(move |e| sink.lock().unwrap().push(e)), seen)
        }

        async fn installed(skill_zip: Vec<u8>, root: &Path) -> (Layout, Sources) {
            let fx = fixture(skill_zip, "6.0.0").await;
            let layout = Layout::new(root.join("ppt"));
            let emit = Emitter::new("install", recorder().0);
            Installer::new(layout.clone(), fx.sources.clone(), CancelToken::default(), emit)
                .unwrap()
                .install()
                .await
                .unwrap();
            (layout, fx.sources)
        }

        fn request(layout: &Layout, sources: &Sources, root: &Path) -> SampleRequest {
            let sample = root.join("sample");
            write(&sample.join("svg_output/01.svg"), "<svg/>");
            SampleRequest {
                layout: layout.clone(),
                sources: sources.clone(),
                sample_dir: sample,
                output_dir: root.join("Documents/PPT Master"),
            }
        }

        async fn run(request: SampleRequest) -> (Result<PathBuf, String>, Vec<JobEvent>) {
            let (reporter, seen) = recorder();
            let emit = Emitter::new("sample", reporter);
            let result = tokio::task::spawn_blocking(move || build(&request, &CancelToken::default(), &emit)).await.unwrap();
            let events = seen.lock().unwrap().clone();
            (result, events)
        }

        #[tokio::test]
        async fn builds_the_deck_into_the_output_folder_and_cleans_up() {
            let tmp = tempfile::tempdir().unwrap();
            let (layout, sources) = installed(fake_skill_zip(false), tmp.path()).await;

            let (result, events) = run(request(&layout, &sources, tmp.path())).await;

            let deck = result.unwrap();
            assert_eq!(deck, tmp.path().join("Documents/PPT Master/PPT Master - exemple.pptx"));
            assert!(deck.is_file());
            let stages: Vec<_> = events.iter().filter(|e| e.kind == EventKind::Stage).map(|e| e.stage.as_str()).collect();
            assert_eq!(stages, vec!["prepare", "finalize", "check", "export"]);
            assert_eq!(events.last().unwrap().kind, EventKind::Done);
            assert!(fs::read_dir(layout.work_dir()).map(|mut d| d.next().is_none()).unwrap_or(true), "work folder removed");
        }

        #[tokio::test]
        async fn never_overwrites_an_earlier_deck() {
            let tmp = tempfile::tempdir().unwrap();
            let (layout, sources) = installed(fake_skill_zip(false), tmp.path()).await;
            run(request(&layout, &sources, tmp.path())).await.0.unwrap();

            let second = run(request(&layout, &sources, tmp.path())).await.0.unwrap();

            assert!(second.ends_with("PPT Master - exemple (2).pptx"));
        }

        #[tokio::test]
        async fn asks_to_install_first() {
            let tmp = tempfile::tempdir().unwrap();
            let fx = fixture(fake_skill_zip(false), "6.0.0").await;
            let layout = Layout::new(tmp.path().join("empty"));

            let (result, events) = run(request(&layout, &fx.sources, tmp.path())).await;

            assert!(result.unwrap_err().contains("pas encore installé"));
            assert_eq!(events.last().unwrap().kind, EventKind::Failed);
        }

        #[tokio::test]
        async fn stops_and_explains_when_the_quality_check_fails() {
            let tmp = tempfile::tempdir().unwrap();
            let (layout, sources) = installed(fake_skill_zip_with(&[("CHECK_FAILS", b"1")]), tmp.path()).await;

            let (result, events) = run(request(&layout, &sources, tmp.path())).await;

            let err = result.unwrap_err();
            assert!(err.contains("code 2") && err.contains("page 3"), "{err}");
            assert_eq!(events.last().unwrap().kind, EventKind::Failed);
            assert!(!tmp.path().join("Documents").exists(), "no deck is written");
            assert!(
                fs::read_dir(layout.work_dir()).map(|mut d| d.next().is_none()).unwrap_or(true),
                "the work folder is removed after a failure"
            );
            assert!(!events.iter().any(|e| e.stage == "export"));
        }
    }
}
