//! Unpacking the downloaded archives. Paths inside an archive are never trusted:
//! anything that would land outside the destination folder aborts the unpacking.

use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;

/// How many files are unpacked between two progress reports.
const PROGRESS_EVERY: usize = 250;

fn io_err(action: &str, path: &Path, e: impl std::fmt::Display) -> String {
    format!("{action} « {} » impossible : {e}", path.display())
}

/// Unpacks only the entries below `prefix` (e.g. `ppt-master/skills/ppt-master/`), dropping the
/// prefix. `on_progress(done, total)` reports entries handled. Returns the number of files written.
pub fn extract_zip_subtree(
    zip_path: &Path,
    prefix: &str,
    dest: &Path,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<usize, String> {
    let file = File::open(zip_path).map_err(|e| io_err("Ouvrir", zip_path, e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Archive illisible : {e}"))?;
    let prefix = Path::new(prefix.trim_end_matches('/'));
    let total = archive.len();
    let mut written = 0;

    for index in 0..total {
        let mut entry = archive.by_index(index).map_err(|e| format!("Archive illisible : {e}"))?;
        let name = entry
            .enclosed_name()
            .ok_or_else(|| format!("Chemin dangereux dans l'archive : {}", String::from_utf8_lossy(entry.name_raw())))?;
        if let Ok(relative) = name.strip_prefix(prefix) {
            // Second line of defence on top of `enclosed_name`: only plain names may remain.
            if relative.components().any(|c| !matches!(c, Component::Normal(_))) {
                return Err(format!("Chemin dangereux dans l'archive : {}", name.display()));
            }
            if !relative.as_os_str().is_empty() {
                let target = dest.join(relative);
                if entry.is_dir() {
                    fs::create_dir_all(&target).map_err(|e| io_err("Créer", &target, e))?;
                } else {
                    write_entry(&mut entry, &target)?;
                    written += 1;
                }
            }
        }
        if index % PROGRESS_EVERY == 0 {
            on_progress(index, total);
        }
    }
    on_progress(total, total);
    Ok(written)
}

/// Writes one program to a temporary name, makes it executable, and only then moves it into place,
/// so a crash never leaves a half-written program at `dest`.
fn install_file(entry: &mut impl io::Read, dest: &Path) -> Result<(), String> {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    let part = dest.with_file_name(name);
    write_entry(entry, &part)?;
    make_executable(&part)?;
    fs::rename(&part, dest).map_err(|e| io_err("Installer", dest, e))
}

fn write_entry(entry: &mut impl io::Read, target: &Path) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| io_err("Créer", parent, e))?;
    }
    let mut out = File::create(target).map_err(|e| io_err("Créer", target, e))?;
    io::copy(entry, &mut out).map_err(|e| io_err("Écrire", target, e))?;
    Ok(())
}

/// Extracts the one file called `file_name` (wherever it sits in the archive) to `dest_file`.
pub fn extract_file_from_tar_gz(archive: &Path, file_name: &str, dest_file: &Path) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| io_err("Ouvrir", archive, e))?;
    let mut tar = tar::Archive::new(GzDecoder::new(file));
    let entries = tar.entries().map_err(|e| format!("Archive illisible : {e}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("Archive illisible : {e}"))?;
        let path: PathBuf = entry.path().map_err(|e| format!("Archive illisible : {e}"))?.into_owned();
        if entry.header().entry_type().is_file() && path.file_name().is_some_and(|n| n == file_name) {
            return install_file(&mut entry, dest_file);
        }
    }
    Err(format!("« {file_name} » est introuvable dans l'archive"))
}

pub fn extract_file_from_zip(archive: &Path, file_name: &str, dest_file: &Path) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| io_err("Ouvrir", archive, e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Archive illisible : {e}"))?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| format!("Archive illisible : {e}"))?;
        let matches = entry.is_file()
            && entry.enclosed_name().and_then(|p| p.file_name().map(|n| n == file_name)).unwrap_or(false);
        if matches {
            return install_file(&mut entry, dest_file);
        }
    }
    Err(format!("« {file_name} » est introuvable dans l'archive"))
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|e| io_err("Rendre exécutable", path, e))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    fn write_tar_gz(path: &Path, entries: &[(&str, &[u8])]) {
        let encoder = flate2::write::GzEncoder::new(File::create(path).unwrap(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(encoder);
        for (name, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, name, *data).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn unpacks_only_the_skill_folder_without_its_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("skill.zip");
        write_zip(
            &zip,
            &[
                ("ppt-master/README.md", b"ignored"),
                ("ppt-master/skills/ppt-master/SKILL.md", b"skill"),
                ("ppt-master/skills/ppt-master/scripts/run.py", b"print(1)"),
            ],
        );
        let dest = tmp.path().join("out");

        let count = extract_zip_subtree(&zip, "ppt-master/skills/ppt-master/", &dest, |_, _| {}).unwrap();

        assert_eq!(count, 2);
        assert_eq!(fs::read_to_string(dest.join("SKILL.md")).unwrap(), "skill");
        assert!(dest.join("scripts/run.py").is_file());
        assert!(!dest.join("README.md").exists());
    }

    #[test]
    fn keeps_non_ascii_file_names() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("skill.zip");
        write_zip(&zip, &[("p/s/templates/brands/中国电信/images/logo.png", b"png")]);
        let dest = tmp.path().join("out");

        extract_zip_subtree(&zip, "p/s", &dest, |_, _| {}).unwrap();

        assert!(dest.join("templates/brands/中国电信/images/logo.png").is_file());
    }

    #[test]
    fn refuses_entries_that_climb_above_the_archive_root() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("evil.zip");
        write_zip(&zip, &[("../../evil.txt", b"x")]);
        let dest = tmp.path().join("out");

        let result = extract_zip_subtree(&zip, "ppt-master/skills/ppt-master/", &dest, |_, _| {});

        assert!(result.unwrap_err().contains("dangereux"));
        assert!(!tmp.path().join("evil.txt").exists());
    }

    #[test]
    fn never_writes_an_entry_that_leaves_the_skill_folder_through_dotdot() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("evil.zip");
        write_zip(
            &zip,
            &[
                ("ppt-master/skills/ppt-master/../../evil.txt", b"x"),
                ("ppt-master/skills/ppt-master/ok.txt", b"ok"),
            ],
        );
        let dest = tmp.path().join("out");

        let _ = extract_zip_subtree(&zip, "ppt-master/skills/ppt-master/", &dest, |_, _| {});

        let written: Vec<_> = walk(tmp.path());
        assert!(written.iter().all(|p| p.file_name().unwrap() != "evil.txt"), "{written:?}");
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.extend(walk(&path));
            } else {
                found.push(path);
            }
        }
        found
    }

    #[test]
    fn reports_progress_up_to_the_total() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("skill.zip");
        write_zip(&zip, &[("p/a.txt", b"a"), ("p/b.txt", b"b")]);
        let mut last = (0, 0);

        extract_zip_subtree(&zip, "p", &tmp.path().join("out"), |done, total| last = (done, total)).unwrap();

        assert_eq!(last, (2, 2));
    }

    #[test]
    fn reports_a_broken_archive() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("bad.zip");
        fs::write(&zip, b"not a zip").unwrap();

        assert!(extract_zip_subtree(&zip, "p", &tmp.path().join("out"), |_, _| {}).is_err());
    }

    #[test]
    fn extracts_one_executable_from_a_tar_gz_wherever_it_sits() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("uv.tar.gz");
        write_tar_gz(&archive, &[("uv-aarch64-apple-darwin/uvx", b"other"), ("uv-aarch64-apple-darwin/uv", b"binary")]);
        let dest = tmp.path().join("bin/uv");

        extract_file_from_tar_gz(&archive, "uv", &dest).unwrap();

        assert_eq!(fs::read(&dest).unwrap(), b"binary");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&dest).unwrap().permissions().mode() & 0o111, 0o111);
        }
    }

    #[test]
    fn extracts_one_executable_from_a_zip() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("uv.zip");
        write_zip(&archive, &[("uvw.exe", b"w"), ("uv.exe", b"exe")]);
        let dest = tmp.path().join("bin/uv.exe");

        extract_file_from_zip(&archive, "uv.exe", &dest).unwrap();

        assert_eq!(fs::read(&dest).unwrap(), b"exe");
    }

    #[test]
    fn leaves_no_partial_file_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("uv.tar.gz");
        write_tar_gz(&archive, &[("uv", b"binary")]);
        let bin = tmp.path().join("bin");

        extract_file_from_tar_gz(&archive, "uv", &bin.join("uv")).unwrap();

        let names: Vec<_> = fs::read_dir(&bin).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("uv")]);
    }

    #[test]
    fn says_so_when_the_executable_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("uv.tar.gz");
        write_tar_gz(&archive, &[("dir/other", b"x")]);

        let err = extract_file_from_tar_gz(&archive, "uv", &tmp.path().join("uv")).unwrap_err();

        assert!(err.contains("introuvable"));
    }
}
