//! Runs one program, passes its output to the screen line by line, and can be stopped.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::cancel::{CancelToken, CANCELLED};
use crate::platform;

/// How many of the last output lines are kept to explain a failure.
const TAIL_LINES: usize = 6;
const POLL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct Spec {
    program: PathBuf,
    args: Vec<OsString>,
    envs: Vec<(String, String)>,
    cwd: Option<PathBuf>,
    timeout: Option<Duration>,
    clean_env: bool,
}

impl Spec {
    pub fn new(program: impl Into<PathBuf>) -> Spec {
        Spec { program: program.into(), args: Vec::new(), envs: Vec::new(), cwd: None, timeout: None, clean_env: false }
    }

    pub fn arg(mut self, arg: impl Into<OsString>) -> Spec {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Spec
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn env(mut self, key: &str, value: impl Into<String>) -> Spec {
        self.envs.push((key.to_string(), value.into()));
        self
    }

    /// The folder the program runs in.
    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Spec {
        self.cwd = Some(dir.into());
        self
    }

    /// Starts the program without the user's environment variables: only what a program needs to
    /// start (`KEPT_ENV`) plus what `env` adds. Used when the program handles untrusted input.
    pub fn clean_env(mut self) -> Spec {
        self.clean_env = true;
        self
    }

    /// Stops the program (and what it started) if it runs longer than this.
    pub fn timeout(mut self, limit: Duration) -> Spec {
        self.timeout = Some(limit);
        self
    }
}

fn pump(reader: impl Read + Send + 'static, tx: mpsc::Sender<String>) {
    thread::spawn(move || {
        for line in BufReader::new(reader).split(b'\n').map_while(Result::ok) {
            let text = String::from_utf8_lossy(&line).trim_end_matches('\r').to_string();
            if tx.send(text).is_err() {
                break;
            }
        }
    });
}

/// What a program still receives when it runs with a clean environment: enough to start on
/// macOS and Windows, and nothing that carries the user's settings, home folder or secrets.
const KEPT_ENV: [&str; 13] = [
    "PATH",
    "TMPDIR",
    "TEMP",
    "TMP",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "NUMBER_OF_PROCESSORS",
];

/// Environment variables that could send the private Python or uv to someone else's libraries,
/// indexes or configuration. They are removed from every child process.
const INHERITED_ENV_TO_CLEAR: [&str; 12] = [
    "PYTHONPATH",
    "PYTHONHOME",
    "PYTHONSTARTUP",
    "PYTHONUSERBASE",
    "VIRTUAL_ENV",
    "CONDA_PREFIX",
    "PIP_INDEX_URL",
    "PIP_EXTRA_INDEX_URL",
    "PIP_CONFIG_FILE",
    "UV_INDEX_URL",
    "UV_EXTRA_INDEX_URL",
    "UV_CONFIG_FILE",
];

/// How long to keep reading the output of a program that has already ended.
const DRAIN_LIMIT: Duration = Duration::from_secs(2);

/// Keeps the last lines for the error message and passes every line to the screen.
struct Output<F: FnMut(&str)> {
    on_line: F,
    tail: Vec<String>,
}

impl<F: FnMut(&str)> Output<F> {
    fn push(&mut self, line: String) {
        if line.trim().is_empty() {
            return;
        }
        (self.on_line)(&line);
        self.tail.push(line);
        if self.tail.len() > TAIL_LINES {
            self.tail.remove(0);
        }
    }
}

/// Reads what is left in the channel until the pipes close or `DRAIN_LIMIT` passes.
fn drain<F: FnMut(&str)>(rx: &mpsc::Receiver<String>, out: &mut Output<F>) {
    let deadline = Instant::now() + DRAIN_LIMIT;
    while Instant::now() < deadline {
        match rx.recv_timeout(POLL) {
            Ok(line) => out.push(line),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// Runs `spec` to the end. Every non-empty output line (stdout and stderr) goes to `on_line`.
/// Returns `Err(CANCELLED)` if stopped, or an error with the exit code and the last lines.
/// Whatever the program started is stopped as well, once the program has ended or was cancelled.
pub fn run(spec: &Spec, cancel: &CancelToken, on_line: impl FnMut(&str)) -> Result<(), String> {
    cancel.check()?;
    let mut command = platform::command(&spec.program);
    command.args(&spec.args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    platform::prepare_group(&mut command);
    if let Some(dir) = &spec.cwd {
        command.current_dir(dir);
    }
    if spec.clean_env {
        command.env_clear();
        let kept = std::env::vars_os().filter(|(key, _)| KEPT_ENV.iter().any(|k| key.eq_ignore_ascii_case(k)));
        command.envs(kept);
    }
    for key in INHERITED_ENV_TO_CLEAR {
        command.env_remove(key);
    }
    // The skill's scripts must only see their own libraries, never the user's site-packages.
    command.env("PYTHONNOUSERSITE", "1");
    for (key, value) in &spec.envs {
        command.env(key, value);
    }
    let mut child = command.spawn().map_err(|e| format!("Impossible de lancer « {} » : {e}", spec.program.display()))?;
    let pid = child.id();

    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        pump(out, tx.clone());
    }
    if let Some(err) = child.stderr.take() {
        pump(err, tx.clone());
    }
    drop(tx);

    let mut output = Output { on_line, tail: Vec::new() };
    let deadline = spec.timeout.map(|limit| Instant::now() + limit);
    loop {
        if deadline.is_some_and(|d| Instant::now() > d) {
            platform::stop_tree(pid);
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("Délai dépassé ({} s)", spec.timeout.map_or(0, |l| l.as_secs())));
        }
        if cancel.is_cancelled() {
            platform::stop_tree(pid);
            let _ = child.kill();
            let _ = child.wait();
            return Err(CANCELLED.to_string());
        }
        match rx.recv_timeout(POLL) {
            Ok(line) => output.push(line),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            // Both pipes are closed, but the program may still be running: keep checking it.
            Err(mpsc::RecvTimeoutError::Disconnected) => thread::sleep(POLL),
        }
        let Some(status) = child.try_wait().map_err(|e| format!("Erreur d'exécution : {e}"))? else {
            continue;
        };
        // What it started may still hold the output pipes: stop it, then collect what is left.
        platform::stop_tree(pid);
        drain(&rx, &mut output);
        if status.success() {
            return Ok(());
        }
        let code = status.code().map_or("inconnu".to_string(), |c| c.to_string());
        return Err(format!("Échec (code {code}) : {}", output.tail.join(" | ")));
    }
}

/// Runs blocking work (unpacking, running a program) off the async runtime.
pub async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| format!("Erreur interne : {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A shell command line that works on the current system.
    fn shell(script_unix: &str, script_windows: &str) -> Spec {
        if cfg!(windows) {
            Spec::new("cmd").args(["/C", script_windows])
        } else {
            Spec::new("sh").args(["-c", script_unix])
        }
    }

    #[test]
    fn passes_stdout_and_stderr_lines_to_the_screen() {
        let mut lines = Vec::new();

        run(&shell("echo one; echo two 1>&2", "echo one& echo two 1>&2"), &CancelToken::default(), |l| {
            lines.push(l.trim().to_string())
        })
        .unwrap();

        lines.sort();
        assert_eq!(lines, vec!["one", "two"]);
    }

    #[test]
    fn explains_a_failure_with_the_exit_code_and_last_lines() {
        let err = run(&shell("echo boom; exit 3", "echo boom& exit /b 3"), &CancelToken::default(), |_| {}).unwrap_err();

        assert!(err.contains("code 3") && err.contains("boom"), "{err}");
    }

    #[test]
    fn reports_a_program_that_cannot_start() {
        let err = run(&Spec::new("/definitely/not/here"), &CancelToken::default(), |_| {}).unwrap_err();

        assert!(err.contains("Impossible de lancer"));
    }

    #[test]
    fn passes_environment_variables_to_the_program() {
        let spec = shell("echo $PPT_TEST_VALUE", "echo %PPT_TEST_VALUE%").env("PPT_TEST_VALUE", "hello");
        let mut lines = Vec::new();

        run(&spec, &CancelToken::default(), |l| lines.push(l.trim().to_string())).unwrap();

        assert_eq!(lines, vec!["hello"]);
    }

    #[test]
    fn stops_a_long_running_program_when_cancelled() {
        let cancel = CancelToken::default();
        let stopper = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            stopper.cancel();
        });
        let started = Instant::now();

        let err = run(&shell("sleep 30", "ping -n 30 127.0.0.1 > nul"), &cancel, |_| {}).unwrap_err();

        assert_eq!(err, CANCELLED);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn does_not_start_when_already_cancelled() {
        let cancel = CancelToken::default();
        cancel.cancel();

        assert_eq!(run(&shell("echo hi", "echo hi"), &cancel, |_| {}).unwrap_err(), CANCELLED);
    }

    #[cfg(unix)]
    #[test]
    fn does_not_wait_for_programs_it_started_in_the_background() {
        let started = Instant::now();

        let result = run(&shell("sleep 30 & echo started", ""), &CancelToken::default(), |_| {});

        assert!(result.is_ok(), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn stops_a_program_that_closed_its_output_but_keeps_running() {
        let cancel = CancelToken::default();
        let stopper = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            stopper.cancel();
        });
        let started = Instant::now();

        let err = run(&shell("exec 1>&- 2>&-; sleep 30", ""), &cancel, |_| {}).unwrap_err();

        assert_eq!(err, CANCELLED);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn strips_python_settings_inherited_from_the_user() {
        let previous = std::env::var_os("PYTHONPATH");
        std::env::set_var("PYTHONPATH", "/somebody-else");
        let mut lines = Vec::new();

        let result = run(&shell("echo \"${PYTHONPATH:-unset}:${PYTHONNOUSERSITE}\"", ""), &CancelToken::default(), |l| {
            lines.push(l.trim().to_string())
        });

        match previous {
            Some(value) => std::env::set_var("PYTHONPATH", value),
            None => std::env::remove_var("PYTHONPATH"),
        }
        result.unwrap();
        assert_eq!(lines, vec!["unset:1"]);
    }

    #[cfg(unix)]
    #[test]
    fn stops_a_program_that_runs_too_long() {
        let spec = shell("sleep 30", "").timeout(Duration::from_millis(400));
        let started = Instant::now();

        let err = run(&spec, &CancelToken::default(), |_| {}).unwrap_err();

        assert!(err.contains("Délai dépassé"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn runs_in_the_requested_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lines = Vec::new();

        run(&shell("pwd", "").cwd(tmp.path()), &CancelToken::default(), |l| lines.push(l.to_string())).unwrap();

        let reported = std::path::Path::new(&lines[0]).canonicalize().unwrap();
        assert_eq!(reported, tmp.path().canonicalize().unwrap());
    }
}
