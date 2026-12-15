//! Installs what PPT Master needs, in resumable steps: uv, the PPT Master skill, a private
//! Python with its libraries, then an integrity check. Nothing is installed on the computer
//! outside PPT Master's own folder.

use std::future::Future;
use std::path::Path;

use std::time::Duration;

use serde::Serialize;

use crate::archive;
use crate::cancel::CancelToken;
use crate::download;
use crate::fsx;
use crate::events::{Emitter, PercentTracker};
use crate::layout::{Layout, Marker};
use crate::manifest::{self, ArchiveKind};
use crate::runner::{self, run_blocking, Spec};

pub const STAGE_UV: &str = "uv";
pub const STAGE_SKILL: &str = "skill";
pub const STAGE_PYTHON: &str = "python";
pub const STAGE_PACKAGES: &str = "packages";
pub const STAGE_VERIFY: &str = "verify";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Longest silence tolerated while downloading; a stalled connection is given up after this.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// What to download and how to check it. `pinned()` is what the app ships with.
#[derive(Debug, Clone)]
pub struct Sources {
    pub uv_version: String,
    pub uv_url: String,
    pub uv_sha256: String,
    pub uv_kind: ArchiveKind,
    /// Name of the uv executable inside its archive.
    pub uv_exe: String,
    pub skill_version: String,
    pub skill_url: String,
    pub skill_sha256: String,
    pub skill_prefix: String,
}

impl Sources {
    pub fn pinned() -> Result<Sources, String> {
        let uv = manifest::current_uv_asset()
            .ok_or_else(|| "Cet ordinateur n'est pas pris en charge (Windows 64 bits, ou Mac).".to_string())?;
        Ok(Sources {
            uv_version: manifest::UV_VERSION.into(),
            uv_url: uv.url(),
            uv_sha256: uv.sha256.into(),
            uv_kind: uv.kind,
            uv_exe: uv.exe.into(),
            skill_version: manifest::SKILL_VERSION.into(),
            skill_url: manifest::SKILL_URL.into(),
            skill_sha256: manifest::SKILL_SHA256.into(),
            skill_prefix: manifest::SKILL_ZIP_PREFIX.into(),
        })
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub ready: bool,
    pub supported: bool,
    pub skill_version: String,
    pub size_bytes: u64,
    pub root: String,
}

pub fn status(layout: &Layout, sources: Option<&Sources>) -> Status {
    let marker = Marker::read(layout);
    let ready = sources.is_some_and(|s| marker.ready_for(&s.uv_version, &s.skill_version) && layout.python_exe().is_file());
    Status {
        ready,
        supported: sources.is_some(),
        skill_version: manifest::SKILL_VERSION.to_string(),
        size_bytes: dir_size(layout.root()),
        root: layout.root().to_string_lossy().into_owned(),
    }
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else { return 0 };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(t) if t.is_dir() => dir_size(&entry.path()),
            Ok(t) if t.is_file() => entry.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

pub struct Installer {
    layout: Layout,
    sources: Sources,
    client: reqwest::Client,
    cancel: CancelToken,
    emit: Emitter,
}

impl Installer {
    pub fn new(layout: Layout, sources: Sources, cancel: CancelToken, emit: Emitter) -> Result<Installer, String> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("PPT-Master/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()
            .map_err(|e| format!("Connexion HTTP impossible à configurer : {e}"))?;
        Ok(Installer { layout, sources, client, cancel, emit })
    }

    /// Runs every step that is not already done. Safe to call again after a failure.
    pub async fn install(&self) -> Result<(), String> {
        self.guard(STAGE_UV, self.ensure_uv()).await?;
        self.guard(STAGE_SKILL, self.ensure_skill()).await?;
        self.ensure_env().await?;
        self.guard(STAGE_VERIFY, self.verify()).await?;
        self.emit.done("PPT Master est prêt.");
        Ok(())
    }

    /// Reports a failed step to the window before passing the error on.
    async fn guard(&self, stage: &str, step: impl Future<Output = Result<(), String>>) -> Result<(), String> {
        let result = step.await;
        if let Err(message) = &result {
            self.emit.failed(stage, message);
        }
        result
    }

    fn update_marker(&self, change: impl FnOnce(&mut Marker)) -> Result<(), String> {
        let mut marker = Marker::read(&self.layout);
        change(&mut marker);
        marker.write(&self.layout)
    }

    async fn download(&self, stage: &str, url: &str, sha256: &str, dest: &Path) -> Result<(), String> {
        let mut tracker = PercentTracker::new();
        let emit = self.emit.clone();
        let stage = stage.to_string();
        let stage_for_progress = stage.clone();
        download::download_verified(&self.client, url, sha256, dest, &self.cancel, move |done, total| {
            if let Some(percent) = tracker.update(done, total) {
                emit.progress(&stage_for_progress, percent);
            }
        })
        .await
    }

    async fn ensure_uv(&self) -> Result<(), String> {
        let marker = Marker::read(&self.layout);
        if marker.uv_is(&self.sources.uv_version) && self.layout.uv_exe().is_file() {
            self.emit.stage_done(STAGE_UV);
            return Ok(());
        }
        self.emit.stage(STAGE_UV, "Téléchargement de uv (installe Python)");
        let archive_name = if self.sources.uv_kind == ArchiveKind::Zip { "uv.zip" } else { "uv.tar.gz" };
        let archive_path = self.layout.download_dir().join(archive_name);
        self.download(STAGE_UV, &self.sources.uv_url, &self.sources.uv_sha256, &archive_path).await?;

        let (kind, exe, dest, archive) =
            (self.sources.uv_kind, self.sources.uv_exe.clone(), self.layout.uv_exe(), archive_path.clone());
        run_blocking(move || match kind {
            ArchiveKind::TarGz => archive::extract_file_from_tar_gz(&archive, &exe, &dest),
            ArchiveKind::Zip => archive::extract_file_from_zip(&archive, &exe, &dest),
        })
        .await?;
        let _ = std::fs::remove_file(&archive_path);

        let version = self.sources.uv_version.clone();
        self.update_marker(|m| m.uv = Some(version))?;
        self.emit.stage_done(STAGE_UV);
        Ok(())
    }

    async fn ensure_skill(&self) -> Result<(), String> {
        let marker = Marker::read(&self.layout);
        if marker.skill_is(&self.sources.skill_version) && self.layout.skill_dir().join("SKILL.md").is_file() {
            self.emit.stage_done(STAGE_SKILL);
            return Ok(());
        }
        self.emit.stage(STAGE_SKILL, "Téléchargement de PPT Master");
        let zip_path = self.layout.download_dir().join("skill.zip");
        self.download(STAGE_SKILL, &self.sources.skill_url, &self.sources.skill_sha256, &zip_path).await?;
        self.cancel.check()?;

        self.emit.stage(STAGE_SKILL, "Décompression de PPT Master");
        let (prefix, skill_dir, tmp_dir) =
            (self.sources.skill_prefix.clone(), self.layout.skill_dir(), self.layout.root().join("skill.tmp"));
        let (emit, zip) = (self.emit.clone(), zip_path.clone());
        run_blocking(move || {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            let mut tracker = PercentTracker::new();
            let files = archive::extract_zip_subtree(&zip, &prefix, &tmp_dir, |done, total| {
                if let Some(percent) = tracker.update(done as u64, Some(total as u64)) {
                    emit.progress(STAGE_SKILL, percent);
                }
            })?;
            if files == 0 {
                return Err("L'archive de PPT Master est vide ou n'a pas la forme attendue.".to_string());
            }
            fsx::replace_dir(&tmp_dir, &skill_dir)
        })
        .await?;
        let _ = std::fs::remove_file(&zip_path);

        // A new skill version may need other libraries: the environment must be rebuilt.
        let version = self.sources.skill_version.clone();
        self.update_marker(|m| {
            m.skill = Some(version);
            m.env = None;
            m.verified = None;
        })?;
        self.emit.stage_done(STAGE_SKILL);
        Ok(())
    }

    fn uv_spec(&self) -> Spec {
        Spec::new(self.layout.uv_exe())
            .env("UV_CACHE_DIR", self.layout.cache_dir().to_string_lossy())
            .env("UV_PYTHON_INSTALL_DIR", self.layout.python_install_dir().to_string_lossy())
            // Never read the user's uv settings, and never use a Python found on this computer.
            .env("UV_NO_CONFIG", "1")
            .env("UV_PYTHON_PREFERENCE", "only-managed")
            .env("UV_NO_PROGRESS", "1")
            .env("PYTHONUTF8", "1")
    }

    async fn run_logged(&self, stage: &'static str, spec: Spec) -> Result<(), String> {
        let (cancel, emit) = (self.cancel.clone(), self.emit.clone());
        run_blocking(move || runner::run(&spec, &cancel, |line| emit.log(stage, line))).await
    }

    async fn ensure_env(&self) -> Result<(), String> {
        let marker = Marker::read(&self.layout);
        if marker.env_is(&self.sources.skill_version) && self.layout.python_exe().is_file() {
            self.emit.stage_done(STAGE_PYTHON);
            self.emit.stage_done(STAGE_PACKAGES);
            return Ok(());
        }
        // A rebuild that is interrupted must not look finished: clear the marker first.
        self.update_marker(|m| {
            m.env = None;
            m.verified = None;
        })?;
        let env = self.layout.env_dir();
        run_blocking(move || fsx::remove_dir_if_exists(&env)).await?;

        self.emit.stage(STAGE_PYTHON, "Installation de Python (une seule fois)");
        let venv = self
            .uv_spec()
            .args(["venv", "--python", manifest::PYTHON_VERSION])
            .arg(self.layout.env_dir());
        self.guard(STAGE_PYTHON, self.run_logged(STAGE_PYTHON, venv)).await?;
        self.emit.stage_done(STAGE_PYTHON);

        self.emit.stage(STAGE_PACKAGES, "Installation des bibliothèques");
        let packages = self
            .uv_spec()
            .args(["pip", "install", "--python"])
            .arg(self.layout.python_exe())
            .arg("-r")
            .arg(self.layout.requirements());
        self.guard(STAGE_PACKAGES, self.run_logged(STAGE_PACKAGES, packages)).await?;

        // The download cache is only needed while installing.
        let (cache, downloads) = (self.layout.cache_dir(), self.layout.download_dir());
        let _ = run_blocking(move || {
            let _ = fsx::remove_dir_if_exists(&cache);
            let _ = fsx::remove_dir_if_exists(&downloads);
            Ok(())
        })
        .await;
        let version = self.sources.skill_version.clone();
        self.update_marker(|m| {
            m.env = Some(version);
            m.verified = None;
        })?;
        self.emit.stage_done(STAGE_PACKAGES);
        Ok(())
    }

    /// Runs the skill's own integrity check with the new Python.
    async fn verify(&self) -> Result<(), String> {
        let marker = Marker::read(&self.layout);
        if marker.verified.as_deref() == Some(self.sources.skill_version.as_str()) {
            self.emit.stage_done(STAGE_VERIFY);
            return Ok(());
        }
        self.emit.stage(STAGE_VERIFY, "Vérification de l'installation");
        let check = Spec::new(self.layout.python_exe())
            .env("PYTHONUTF8", "1")
            .arg(self.layout.script("attribution_guard.py"));
        self.run_logged(STAGE_VERIFY, check)
            .await
            .map_err(|e| format!("La vérification de PPT Master a échoué. {e}"))?;
        let version = self.sources.skill_version.clone();
        self.update_marker(|m| m.verified = Some(version))?;
        self.emit.stage_done(STAGE_VERIFY);
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::events::{EventKind, JobEvent, Reporter};
    use crate::testkit::{fake_skill_zip, fixture, hit_count};
    use std::sync::{Arc, Mutex};

    fn recorder() -> (Reporter, Arc<Mutex<Vec<JobEvent>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        (Arc::new(move |e| sink.lock().unwrap().push(e)), seen)
    }

    fn installer(layout: &Layout, sources: Sources) -> (Installer, Arc<Mutex<Vec<JobEvent>>>) {
        let (reporter, seen) = recorder();
        let emit = Emitter::new("install", reporter);
        (Installer::new(layout.clone(), sources, CancelToken::default(), emit).unwrap(), seen)
    }

    fn started_stages(events: &[JobEvent]) -> Vec<String> {
        let mut stages: Vec<String> = Vec::new();
        for e in events.iter().filter(|e| e.kind == EventKind::Stage) {
            if stages.last() != Some(&e.stage) {
                stages.push(e.stage.clone());
            }
        }
        stages
    }

    #[tokio::test]
    async fn installs_every_step_in_order_and_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("ppt"));
        let fx = fixture(fake_skill_zip(false), "6.0.0").await;
        let (installer, seen) = installer(&layout, fx.sources.clone());

        installer.install().await.unwrap();

        let events = seen.lock().unwrap();
        assert_eq!(started_stages(&events), vec!["uv", "skill", "python", "packages", "verify"]);
        assert_eq!(events.last().unwrap().kind, EventKind::Done);
        assert!(layout.uv_exe().is_file() && layout.python_exe().is_file());
        assert_eq!(std::fs::read_to_string(layout.skill_dir().join("SKILL.md")).unwrap(), "skill");
        assert!(!layout.skill_dir().join("README.md").exists());
        assert!(!layout.cache_dir().exists() && !layout.download_dir().exists());
        assert!(status(&layout, Some(&fx.sources)).ready);
    }

    #[tokio::test]
    async fn reports_download_progress_and_program_output() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("ppt"));
        let fx = fixture(fake_skill_zip(false), "6.0.0").await;
        let (installer, seen) = installer(&layout, fx.sources.clone());

        installer.install().await.unwrap();

        let events = seen.lock().unwrap();
        assert!(events.iter().any(|e| e.kind == EventKind::Progress && e.stage == "uv" && e.percent == Some(100)));
        assert!(events.iter().any(|e| e.kind == EventKind::Log && e.message.contains("CPython 3.12")));
    }

    #[tokio::test]
    async fn a_second_run_downloads_and_runs_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("ppt"));
        let fx = fixture(fake_skill_zip(false), "6.0.0").await;
        installer(&layout, fx.sources.clone()).0.install().await.unwrap();

        let (again, seen) = installer(&layout, fx.sources.clone());
        again.install().await.unwrap();

        assert_eq!(hit_count(&fx.hits, "/uv.tar.gz"), 1);
        assert_eq!(hit_count(&fx.hits, "/skill-6.0.0.zip"), 1);
        assert!(seen.lock().unwrap().iter().all(|e| e.kind != EventKind::Log));
    }

    #[tokio::test]
    async fn resumes_after_a_failed_download_without_repeating_finished_steps() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("ppt"));
        let fx = fixture(fake_skill_zip(false), "6.0.0").await;
        let broken = Sources { skill_sha256: "00".repeat(32), ..fx.sources.clone() };
        let (installer_broken, seen) = installer(&layout, broken);

        let err = installer_broken.install().await.unwrap_err();

        assert!(err.contains("corrompu"));
        let failed = seen.lock().unwrap().iter().find(|e| e.kind == EventKind::Failed).cloned().unwrap();
        assert_eq!(failed.stage, "skill");
        assert!(!status(&layout, Some(&fx.sources)).ready);

        installer(&layout, fx.sources.clone()).0.install().await.unwrap();

        assert_eq!(hit_count(&fx.hits, "/uv.tar.gz"), 1, "uv was not downloaded again");
        assert!(status(&layout, Some(&fx.sources)).ready);
    }

    #[tokio::test]
    async fn a_new_skill_version_rebuilds_the_environment() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("ppt"));
        let old = fixture(fake_skill_zip(false), "6.0.0").await;
        installer(&layout, old.sources.clone()).0.install().await.unwrap();
        std::fs::write(layout.env_dir().join("old-environment"), "x").unwrap();

        let new = fixture(fake_skill_zip(false), "6.1.0").await;
        let sources = Sources { uv_url: old.sources.uv_url.clone(), ..new.sources.clone() };
        let (upgrade, seen) = installer(&layout, sources.clone());
        upgrade.install().await.unwrap();

        assert!(!layout.env_dir().join("old-environment").exists(), "the environment was recreated");
        assert_eq!(started_stages(&seen.lock().unwrap()), vec!["skill", "python", "packages", "verify"]);
        assert!(status(&layout, Some(&sources)).ready);
        assert!(!status(&layout, Some(&old.sources)).ready);
    }

    #[tokio::test]
    async fn a_failing_integrity_check_stops_the_installation() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("ppt"));
        let fx = fixture(fake_skill_zip(true), "6.0.0").await;
        let (installer, seen) = installer(&layout, fx.sources.clone());

        let err = installer.install().await.unwrap_err();

        assert!(err.contains("vérification"), "{err}");
        assert_eq!(seen.lock().unwrap().iter().find(|e| e.kind == EventKind::Failed).unwrap().stage, "verify");
        assert!(!status(&layout, Some(&fx.sources)).ready);
    }

    #[tokio::test]
    async fn does_nothing_when_already_cancelled() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("ppt"));
        let fx = fixture(fake_skill_zip(false), "6.0.0").await;
        let cancel = CancelToken::default();
        cancel.cancel();
        let emit = Emitter::new("install", recorder().0);

        let err = Installer::new(layout.clone(), fx.sources.clone(), cancel, emit).unwrap().install().await.unwrap_err();

        assert_eq!(err, crate::cancel::CANCELLED);
        assert!(!layout.uv_exe().exists());
    }

    #[tokio::test]
    async fn an_interrupted_rebuild_is_not_mistaken_for_a_finished_one() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("ppt"));
        let fx = fixture(fake_skill_zip(false), "6.0.0").await;
        installer(&layout, fx.sources.clone()).0.install().await.unwrap();
        // The Python is gone, so the next run rebuilds the environment; pip then fails, as if the
        // network dropped halfway through the rebuild.
        std::fs::remove_file(layout.python_exe()).unwrap();
        std::fs::write(layout.uv_dir().join("PIP_FAILS"), "1").unwrap();

        assert!(installer(&layout, fx.sources.clone()).0.install().await.is_err());

        assert_eq!(Marker::read(&layout).env, None, "the environment is not marked as built");
        assert!(!status(&layout, Some(&fx.sources)).ready);

        std::fs::remove_file(layout.uv_dir().join("PIP_FAILS")).unwrap();
        installer(&layout, fx.sources.clone()).0.install().await.unwrap();
        assert!(status(&layout, Some(&fx.sources)).ready);
    }

    #[test]
    fn status_of_an_empty_folder_is_not_ready() {
        let tmp = tempfile::tempdir().unwrap();
        let st = status(&Layout::new(tmp.path().join("nothing")), None);

        assert_eq!((st.ready, st.supported, st.size_bytes), (false, false, 0));
    }
}
