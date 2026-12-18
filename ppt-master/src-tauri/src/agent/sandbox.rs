//! Decides which files the AI may touch. It can read its own working folder and the PPT Master
//! skill, and write only in the working folder. `..` and symbolic links cannot get out.

use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

#[derive(Debug, Clone)]
pub struct Sandbox {
    workspace: PathBuf,
    skill: PathBuf,
}

impl Sandbox {
    /// Both folders must exist; they are resolved once so later checks compare real paths.
    pub fn new(workspace: &Path, skill: &Path) -> Result<Sandbox, String> {
        let canon = |p: &Path| p.canonicalize().map_err(|e| format!("Dossier introuvable « {} » : {e}", p.display()));
        Ok(Sandbox { workspace: canon(workspace)?, skill: canon(skill)? })
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    pub fn skill(&self) -> &Path {
        &self.skill
    }

    /// The real path `raw` points to, if the AI may use it that way.
    /// A relative path is relative to the working folder.
    pub fn resolve(&self, raw: &str, access: Access) -> Result<PathBuf, String> {
        if raw.trim().is_empty() || raw.contains('\0') {
            return Err("Chemin vide ou invalide.".to_string());
        }
        let wanted = Path::new(raw);
        let joined = if wanted.is_absolute() { wanted.to_path_buf() } else { self.workspace.join(wanted) };
        let real = real_path(&normalize(&joined)?)?;

        let in_workspace = real.starts_with(&self.workspace);
        let in_skill = real.starts_with(&self.skill);
        match access {
            Access::Write if in_workspace => Ok(real),
            Access::Read if in_workspace || in_skill => Ok(real),
            Access::Write if in_skill => Err("Le dossier de PPT Master est en lecture seule.".to_string()),
            _ => Err(format!("Accès refusé : « {raw} » est en dehors du dossier de travail.")),
        }
    }
}

/// Removes `.` and `..` without touching the disk; fails if `..` would leave the root.
fn normalize(path: &Path) -> Result<PathBuf, String> {
    let mut parts: Vec<Component> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                _ => return Err("Chemin invalide.".to_string()),
            },
            other => parts.push(other),
        }
    }
    Ok(parts.iter().collect())
}

/// Resolves symbolic links in the part of the path that exists and keeps the rest as written.
fn real_path(path: &Path) -> Result<PathBuf, String> {
    let mut existing = path.to_path_buf();
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    // `symlink_metadata` sees a link even when its target is missing; `exists` would not, and a
    // write through such a link would create the target outside the sandbox.
    while existing.symlink_metadata().is_err() {
        let Some(name) = existing.file_name().map(|n| n.to_os_string()) else {
            return Err("Chemin invalide.".to_string());
        };
        missing.push(name);
        if !existing.pop() {
            return Err("Chemin invalide.".to_string());
        }
    }
    let mut real = existing.canonicalize().map_err(|e| format!("Chemin illisible : {e}"))?;
    real.extend(missing.iter().rev());
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _tmp: tempfile::TempDir,
        sandbox: Sandbox,
        root: PathBuf,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for dir in ["work", "skill/scripts"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::write(root.join("secret.txt"), "x").unwrap();
        std::fs::write(root.join("skill/SKILL.md"), "x").unwrap();
        let sandbox = Sandbox::new(&root.join("work"), &root.join("skill")).unwrap();
        Fixture { _tmp: tmp, sandbox, root }
    }

    #[test]
    fn relative_paths_are_inside_the_working_folder() {
        let f = fixture();

        let path = f.sandbox.resolve("projects/deck/notes.md", Access::Write).unwrap();

        assert_eq!(path, f.root.join("work/projects/deck/notes.md"));
    }

    #[test]
    fn the_skill_can_be_read_but_not_written() {
        let f = fixture();
        let skill_file = f.root.join("skill/SKILL.md");

        assert!(f.sandbox.resolve(skill_file.to_str().unwrap(), Access::Read).is_ok());
        let err = f.sandbox.resolve(skill_file.to_str().unwrap(), Access::Write).unwrap_err();
        assert!(err.contains("lecture seule"), "{err}");
    }

    #[test]
    fn other_places_are_refused() {
        let f = fixture();
        let outside = f.root.join("secret.txt");

        assert!(f.sandbox.resolve(outside.to_str().unwrap(), Access::Read).is_err());
        assert!(f.sandbox.resolve("/etc/passwd", Access::Read).is_err());
    }

    #[test]
    fn dotdot_cannot_climb_out() {
        let f = fixture();

        assert!(f.sandbox.resolve("../secret.txt", Access::Read).is_err());
        assert!(f.sandbox.resolve("a/../../secret.txt", Access::Write).is_err());
        assert!(f.sandbox.resolve("a/../b.txt", Access::Write).is_ok(), "staying inside is fine");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_pointing_outside_is_refused() {
        let f = fixture();
        std::os::unix::fs::symlink(f.root.join("secret.txt"), f.root.join("work/link.txt")).unwrap();
        std::os::unix::fs::symlink(&f.root, f.root.join("work/up")).unwrap();

        assert!(f.sandbox.resolve("link.txt", Access::Read).is_err());
        assert!(f.sandbox.resolve("up/secret.txt", Access::Read).is_err());
        assert!(f.sandbox.resolve("up/newfile.txt", Access::Write).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_file_that_does_not_exist_yet_is_refused() {
        let f = fixture();
        let target = f.root.join("not-yet.txt");
        std::os::unix::fs::symlink(&target, f.sandbox.workspace().join("dangling")).unwrap();

        assert!(f.sandbox.resolve("dangling", Access::Write).is_err());
        assert!(f.sandbox.resolve("dangling/child.txt", Access::Write).is_err());
    }

    #[test]
    fn empty_paths_are_refused() {
        let f = fixture();

        assert!(f.sandbox.resolve("", Access::Read).is_err());
        assert!(f.sandbox.resolve("   ", Access::Read).is_err());
    }
}
