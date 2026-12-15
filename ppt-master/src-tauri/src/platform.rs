//! Small differences between macOS and Windows.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

/// A command that never opens a console window on Windows.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// The program and arguments that show `path` in Finder / File Explorer
/// (a file is selected, a folder is opened).
pub fn reveal_command(path: &Path, is_dir: bool) -> (&'static str, Vec<OsString>) {
    if cfg!(windows) {
        if is_dir {
            ("explorer", vec![path.as_os_str().to_owned()])
        } else {
            let mut arg = OsString::from("/select,");
            arg.push(path.as_os_str());
            ("explorer", vec![arg])
        }
    } else if is_dir {
        ("open", vec![path.as_os_str().to_owned()])
    } else {
        ("open", vec![OsString::from("-R"), path.as_os_str().to_owned()])
    }
}

pub fn reveal(path: &Path) -> std::io::Result<()> {
    let (program, args) = reveal_command(path, path.is_dir());
    // explorer.exe reports exit code 1 even when it works, so only spawning is checked.
    Command::new(program).args(args).status().map(|_| ())
}

/// Opens a web page in the default browser. Callers pass fixed addresses only.
pub fn open_url(url: &str) -> std::io::Result<()> {
    let program = if cfg!(windows) { "explorer" } else { "open" };
    Command::new(program).arg(url).status().map(|_| ())
}

/// Opens a file with the application the system associates with it.
pub fn open_file(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) { "explorer" } else { "open" };
    Command::new(program).arg(path).status().map(|_| ())
}

/// Puts a program in its own process group (Unix), so everything it starts can be stopped with it.
#[cfg(unix)]
pub fn prepare_group(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

/// Windows: nothing to prepare; the tree is stopped with `taskkill /T` (see `stop_tree`).
#[cfg(windows)]
pub fn prepare_group(_cmd: &mut Command) {}

/// Stops the program `pid` and everything it started. Errors are ignored: it may have ended already.
#[cfg(unix)]
pub fn stop_tree(pid: u32) {
    let _ = Command::new("kill")
        .arg("-KILL")
        .arg(format!("-{pid}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Windows: `taskkill /T` stops the live tree. Programs started by a child that already ended
/// cannot be found again, which is why the runner also stops reading their output after a limit.
#[cfg(windows)]
pub fn stop_tree(pid: u32) {
    let _ = command("taskkill")
        .arg("/T")
        .arg("/F")
        .arg("/PID")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_a_file_and_opens_a_folder() {
        let (program, file_args) = reveal_command(Path::new("/x/deck.pptx"), false);
        let (_, dir_args) = reveal_command(Path::new("/x"), true);

        if cfg!(windows) {
            assert_eq!(program, "explorer");
            assert_eq!(file_args, vec![OsString::from("/select,/x/deck.pptx")]);
        } else {
            assert_eq!(program, "open");
            assert_eq!(file_args, vec![OsString::from("-R"), OsString::from("/x/deck.pptx")]);
        }
        assert_eq!(dir_args, vec![OsString::from("/x")]);
    }
}
