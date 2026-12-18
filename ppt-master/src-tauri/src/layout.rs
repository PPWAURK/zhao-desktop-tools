//! Where PPT Master keeps its own copy of uv, Python and the skill.
//! Folder names are short on purpose: Windows limits paths to 260 characters.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};


#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    root: PathBuf,
}

impl Layout {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Layout { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn uv_dir(&self) -> PathBuf {
        self.root.join("uv")
    }

    pub fn uv_exe(&self) -> PathBuf {
        self.uv_dir().join(if cfg!(windows) { "uv.exe" } else { "uv" })
    }

    /// The PPT Master skill (scripts, workflows, templates).
    pub fn skill_dir(&self) -> PathBuf {
        self.root.join("skill")
    }

    pub fn script(&self, name: &str) -> PathBuf {
        self.skill_dir().join("scripts").join(name)
    }

    pub fn requirements(&self) -> PathBuf {
        self.skill_dir().join("requirements.txt")
    }

    /// The private Python environment with the skill's libraries.
    pub fn env_dir(&self) -> PathBuf {
        self.root.join("env")
    }

    pub fn python_exe(&self) -> PathBuf {
        if cfg!(windows) {
            self.env_dir().join("Scripts").join("python.exe")
        } else {
            self.env_dir().join("bin").join("python")
        }
    }

    /// uv's download cache.
    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    /// Where uv puts the Python it downloads.
    pub fn python_install_dir(&self) -> PathBuf {
        self.root.join("py")
    }

    /// Downloaded archives, deleted once unpacked.
    pub fn download_dir(&self) -> PathBuf {
        self.root.join("dl")
    }

    /// Temporary projects used while building a deck.
    pub fn work_dir(&self) -> PathBuf {
        self.root.join("work")
    }

    pub fn marker_file(&self) -> PathBuf {
        self.root.join("installed.json")
    }
}

/// What has been installed so far; written after every finished step so an interrupted
/// installation resumes where it stopped.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub uv: Option<String>,
    pub skill: Option<String>,
    /// Skill version the Python environment was built for.
    pub env: Option<String>,
    /// Skill version whose integrity check passed.
    pub verified: Option<String>,
}

impl Marker {
    /// A missing or unreadable file means "nothing installed yet".
    pub fn read(layout: &Layout) -> Marker {
        std::fs::read_to_string(layout.marker_file())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn write(&self, layout: &Layout) -> Result<(), String> {
        std::fs::create_dir_all(layout.root()).map_err(|e| format!("Impossible de créer le dossier : {e}"))?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(layout.marker_file(), text).map_err(|e| format!("Impossible d'enregistrer l'état : {e}"))
    }

    pub fn uv_is(&self, version: &str) -> bool {
        self.uv.as_deref() == Some(version)
    }

    pub fn skill_is(&self, version: &str) -> bool {
        self.skill.as_deref() == Some(version)
    }

    pub fn env_is(&self, skill_version: &str) -> bool {
        self.env.as_deref() == Some(skill_version)
    }

    /// Everything is installed at exactly these versions and the integrity check passed.
    pub fn ready_for(&self, uv_version: &str, skill_version: &str) -> bool {
        self.uv_is(uv_version)
            && self.skill_is(skill_version)
            && self.env_is(skill_version)
            && self.verified.as_deref() == Some(skill_version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_every_part_under_one_short_root() {
        let layout = Layout::new("/data/ppt");
        for dir in [layout.uv_dir(), layout.skill_dir(), layout.env_dir(), layout.cache_dir(), layout.work_dir()] {
            assert!(dir.starts_with("/data/ppt"));
        }
        assert_eq!(layout.script("svg_to_pptx.py"), Path::new("/data/ppt/skill/scripts/svg_to_pptx.py"));
    }

    #[test]
    fn finds_python_and_uv_where_each_system_puts_them() {
        let layout = Layout::new("/r");
        if cfg!(windows) {
            assert!(layout.python_exe().ends_with("Scripts/python.exe") || layout.python_exe().ends_with("Scripts\\python.exe"));
            assert!(layout.uv_exe().to_string_lossy().ends_with("uv.exe"));
        } else {
            assert_eq!(layout.python_exe(), Path::new("/r/env/bin/python"));
            assert_eq!(layout.uv_exe(), Path::new("/r/uv/uv"));
        }
    }

    #[test]
    fn marker_round_trips_and_defaults_when_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("root"));
        assert_eq!(Marker::read(&layout), Marker::default());

        let marker = Marker { uv: Some("0.13.14".into()), ..Marker::default() };
        marker.write(&layout).unwrap();

        assert_eq!(Marker::read(&layout), marker);
    }

    #[test]
    fn broken_marker_file_counts_as_nothing_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path());
        std::fs::write(layout.marker_file(), "{ not json").unwrap();

        assert_eq!(Marker::read(&layout), Marker::default());
    }

    #[test]
    fn ready_needs_every_step_at_the_expected_versions() {
        let v = |s: &str| Some(s.to_string());
        let full = Marker { uv: v("1.0"), skill: v("2.0"), env: v("2.0"), verified: v("2.0") };
        assert!(full.ready_for("1.0", "2.0"));
        assert!(!full.ready_for("1.1", "2.0"));
        assert!(!full.ready_for("1.0", "2.1"));
        assert!(!Marker { verified: None, ..full.clone() }.ready_for("1.0", "2.0"));
        assert!(!Marker { env: v("1.9"), ..full }.ready_for("1.0", "2.0"));
    }
}
