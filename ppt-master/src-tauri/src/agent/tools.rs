//! The four tools the AI can use. They work on files inside the sandbox and run the PPT Master
//! scripts with the private Python. There is no shell, so the AI cannot run anything else.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::sandbox::{Access, Sandbox};
use crate::cancel::{CancelToken, CANCELLED};
use crate::runner::{self, Spec};

const MAX_READ_BYTES: u64 = 8 * 1024 * 1024;
const MAX_READ_CHARS: usize = 80_000;
const DEFAULT_READ_LINES: usize = 2000;
const MAX_WRITE_BYTES: usize = 3 * 1024 * 1024;
const MAX_LIST_ENTRIES: usize = 400;
const MAX_ARGS: usize = 60;
const MAX_ARG_CHARS: usize = 4000;
const MAX_OUTPUT_CHARS: usize = 16_000;
const DEFAULT_TIMEOUT_SECS: u64 = 300;
const MAX_TIMEOUT_SECS: u64 = 900;
/// Everything the AI may write during one deck, all files together.
const MAX_TOTAL_WRITE_BYTES: u64 = 300 * 1024 * 1024;
/// Folder inside the working folder that scripts see as the user's home folder.
const SCRIPT_HOME: &str = ".home";
/// An address nothing listens on. Scripts are told to send web requests through it, so a
/// document that asks a converter to fetch something from the internet gets nothing.
const NO_NETWORK_PROXY: &str = "http://127.0.0.1:9";
const PROXY_VARIABLES: [&str; 6] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"];
/// The only scripts the AI may run: the ones a deck is built with, all working on local files.
/// Anything that talks to the internet, opens a page for a person, generates images or sound, or
/// changes the installation is left out on purpose.
const ALLOWED_SCRIPTS: [&str; 29] = [
    "analyze_images.py",
    "animation_config.py",
    "attribution_guard.py",
    "chart_recall.py",
    "compact_svg_coordinates.py",
    "compact_svg_styles.py",
    "finalize_svg.py",
    "icon_sync.py",
    "image_treat.py",
    "page_context.py",
    "pptx_animations.py",
    "pptx_delivery_check.py",
    "preset_shape_svg.py",
    "project_manager.py",
    "rotate_images.py",
    "semantic_table.py",
    "shape_boolean_svg.py",
    "slice_images.py",
    "slide_roster.py",
    "source_to_md.py",
    "stamp_native_fallbacks.py",
    "svg_position_calculator.py",
    "svg_quality_checker.py",
    "svg_to_pptx.py",
    "text_measure.py",
    "total_md_split.py",
    "visualization_catalog.py",
    "visualization_recall.py",
    "workflow_log.py",
];

/// What the tools need; cheap to clone so it can move to a worker thread.
#[derive(Clone)]
pub struct ToolEnv {
    pub sandbox: Sandbox,
    pub python: PathBuf,
    pub cancel: CancelToken,
    /// Bytes written by `write_file` so far, shared by every clone.
    written: Arc<AtomicU64>,
}

impl ToolEnv {
    pub fn new(sandbox: Sandbox, python: impl Into<PathBuf>, cancel: CancelToken) -> ToolEnv {
        ToolEnv { sandbox, python: python.into(), cancel, written: Arc::new(AtomicU64::new(0)) }
    }
}

/// The tool definitions sent to the model.
pub fn definitions() -> Value {
    json!([
        {
            "name": "read_file",
            "description": "Read a text file (a skill document, a source document converted to Markdown, an SVG page, a note). Paths may be absolute or relative to the working folder. Long files are returned by line ranges.",
            "eager_input_streaming": true,
            "input_schema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "offset": {"type": "integer", "description": "First line to read, starting at 1."},
                    "limit": {"type": "integer", "description": "Number of lines to read (default 2000)."}
                },
                "required": ["path"]
            }
        },
        {
            "name": "write_file",
            "description": "Create or overwrite a text file in the working folder (parent folders are created). Use it for SVG pages, notes and Markdown.",
            "eager_input_streaming": true,
            "input_schema": {
                "type": "object",
                "properties": {"path": {"type": "string"}, "content": {"type": "string"}},
                "required": ["path", "content"]
            }
        },
        {
            "name": "list_dir",
            "description": "List the entries of a folder (folders end with /).",
            "eager_input_streaming": true,
            "input_schema": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}
        },
        {
            "name": "run_script",
            "description": "Run one of the PPT Master Python scripts, like `python3 ${SKILL_DIR}/scripts/<script> <args>`. Give the script as a file name under scripts/ (for example \"project_manager.py\") and the arguments as a list. It runs in the working folder. Every path argument must be inside the working folder; web addresses are not available. Give an option and its value as two items (\"-o\", \"out.md\") or as \"--option=value\". Returns the combined output.",
            "eager_input_streaming": true,
            "input_schema": {
                "type": "object",
                "properties": {
                    "script": {"type": "string"},
                    "args": {"type": "array", "items": {"type": "string"}},
                    "timeout_seconds": {"type": "integer", "description": "Default 300, maximum 900."}
                },
                "required": ["script"]
            }
        }
    ])
}

/// Runs one tool call. `Ok` is the result; `Err` is an error message for the AI to read.
pub fn execute(env: &ToolEnv, name: &str, input: &Value) -> Result<String, String> {
    match name {
        "read_file" => read_file(env, input),
        "write_file" => write_file(env, input),
        "list_dir" => list_dir(env, input),
        "run_script" => run_script(env, input),
        other => Err(format!("Outil inconnu : {other}")),
    }
}

fn text_arg<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input[key].as_str().ok_or_else(|| format!("Argument « {key} » manquant ou invalide (texte attendu)."))
}

fn number_arg(input: &Value, key: &str, default: u64) -> Result<u64, String> {
    match &input[key] {
        Value::Null => Ok(default),
        v => v.as_u64().ok_or_else(|| format!("Argument « {key} » invalide (entier positif attendu).")),
    }
}

fn read_file(env: &ToolEnv, input: &Value) -> Result<String, String> {
    let path = env.sandbox.resolve(text_arg(input, "path")?, Access::Read)?;
    let size = fs::metadata(&path).map_err(|e| format!("Fichier illisible : {e}"))?.len();
    if size > MAX_READ_BYTES {
        return Err(format!("Fichier trop gros ({} Mo).", size / 1_000_000));
    }
    let bytes = fs::read(&path).map_err(|e| format!("Fichier illisible : {e}"))?;
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return Err("Fichier binaire : lecture impossible.".to_string());
    }
    let text = String::from_utf8_lossy(&bytes);
    let offset = number_arg(input, "offset", 1)?.max(1) as usize;
    let limit = number_arg(input, "limit", DEFAULT_READ_LINES as u64)?.max(1) as usize;
    let total = text.lines().count();
    let mut shown: String = text.lines().skip(offset - 1).take(limit).collect::<Vec<_>>().join("\n");
    let mut note = String::new();
    if shown.chars().count() > MAX_READ_CHARS {
        shown = shown.chars().take(MAX_READ_CHARS).collect();
        note = format!("\n[Coupé à {MAX_READ_CHARS} caractères : relisez avec offset/limit pour la suite.]");
    } else if offset - 1 + limit < total {
        note = format!("\n[Lignes {offset}-{} sur {total} : utilisez offset pour lire la suite.]", offset - 1 + limit);
    }
    Ok(format!("{shown}{note}"))
}

fn write_file(env: &ToolEnv, input: &Value) -> Result<String, String> {
    let path = env.sandbox.resolve(text_arg(input, "path")?, Access::Write)?;
    let content = text_arg(input, "content")?;
    if is_program_file(&path) {
        return Err("Ce type de fichier ne peut pas être écrit ici.".to_string());
    }
    if content.len() > MAX_WRITE_BYTES {
        return Err(format!("Contenu trop gros ({} Mo) : découpez le fichier.", content.len() / 1_000_000));
    }
    let total = env.written.fetch_add(content.len() as u64, Ordering::SeqCst) + content.len() as u64;
    if total > MAX_TOTAL_WRITE_BYTES {
        return Err("Limite d'écriture atteinte pour cette présentation.".to_string());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Impossible de créer le dossier : {e}"))?;
    }
    fs::write(&path, content).map_err(|e| format!("Impossible d'écrire le fichier : {e}"))?;
    Ok(format!("{} octets écrits.", content.len()))
}

/// Files the system could start as a program, or that Python would load as code on its own.
fn is_program_file(path: &Path) -> bool {
    const PROGRAM_EXTENSIONS: [&str; 14] =
        ["exe", "com", "bat", "cmd", "dll", "ps1", "vbs", "js", "msi", "scr", "lnk", "app", "command", "pth"];
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    PROGRAM_EXTENSIONS.contains(&extension.as_str())
}

fn list_dir(env: &ToolEnv, input: &Value) -> Result<String, String> {
    let path = env.sandbox.resolve(text_arg(input, "path")?, Access::Read)?;
    let mut names: Vec<String> = fs::read_dir(&path)
        .map_err(|e| format!("Dossier illisible : {e}"))?
        .filter_map(Result::ok)
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() {
                format!("{name}/")
            } else {
                name
            }
        })
        .collect();
    names.sort();
    let extra = names.len().saturating_sub(MAX_LIST_ENTRIES);
    names.truncate(MAX_LIST_ENTRIES);
    let mut out = names.join("\n");
    if extra > 0 {
        out.push_str(&format!("\n[… et {extra} autres]"));
    }
    Ok(out)
}

/// The script file the AI named, if it is one of the scripts it may run.
fn resolve_script(env: &ToolEnv, raw: &str) -> Result<PathBuf, String> {
    let scripts = env.sandbox.skill().join("scripts");
    let wanted = Path::new(raw.trim());
    let relative = wanted
        .strip_prefix("skills/ppt-master")
        .or_else(|_| wanted.strip_prefix(env.sandbox.skill()))
        .unwrap_or(wanted);
    let relative = relative.strip_prefix("scripts").unwrap_or(relative);
    let name = relative.to_str().unwrap_or_default();
    if !ALLOWED_SCRIPTS.contains(&name) {
        return Err(format!("Le script « {raw} » n'est pas disponible dans cette application."));
    }
    let path = env.sandbox.resolve(scripts.join(name).to_str().ok_or("Chemin invalide.")?, Access::Read)?;
    // The real file must be the one in scripts/ itself: not a link to something else.
    if path.parent() != Some(scripts.as_path()) || !path.is_file() {
        return Err(format!("Le script « {raw} » est introuvable."));
    }
    Ok(path)
}

fn is_number(text: &str) -> bool {
    text.parse::<f64>().is_ok()
}

fn is_option_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The scripts receive their arguments as written, so every argument is checked before the
/// script starts: it must not be able to name a file outside the working folder or a web address.
fn check_args(env: &ToolEnv, args: &[String]) -> Result<(), String> {
    for arg in args {
        check_arg(env, arg).map_err(|e| format!("Argument « {arg} » refusé : {e}"))?;
    }
    Ok(())
}

fn check_arg(env: &ToolEnv, arg: &str) -> Result<(), String> {
    if let Some(long) = arg.strip_prefix("--") {
        return match long.split_once('=') {
            Some((name, value)) if is_option_name(name) => check_value(env, value),
            None if long.is_empty() || is_option_name(long) => Ok(()),
            _ => Err("nom d'option invalide.".to_string()),
        };
    }
    if arg.len() > 1 && arg.starts_with('-') && !is_number(arg) {
        // "-o/somewhere" would hide a path behind the option letter.
        let is_single_letter = arg.len() == 2 && arg.as_bytes()[1].is_ascii_alphabetic();
        return if is_single_letter {
            Ok(())
        } else {
            Err("donnez l'option et sa valeur séparément, par exemple \"-o\" puis \"sortie.md\".".to_string())
        };
    }
    check_value(env, arg)
}

/// A value is accepted when, read as a path, it stays inside the working folder. Plain words
/// (a project name, a colour, a sentence) pass, because as paths they are inside it too.
fn check_value(env: &ToolEnv, value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    if value.contains('\0') {
        return Err("caractère invalide.".to_string());
    }
    if value.contains("://") {
        return Err("les adresses web ne sont pas disponibles ici.".to_string());
    }
    if value.starts_with('~') || value.starts_with('@') {
        return Err("écrivez un chemin du dossier de travail.".to_string());
    }
    if value.split(['/', '\\']).any(|part| part == "..") {
        return Err("« .. » n'est pas accepté ; écrivez le chemin complet dans le dossier de travail.".to_string());
    }
    let bytes = value.as_bytes();
    let drive_relative = bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && !matches!(bytes.get(2), Some(b'/' | b'\\'));
    if drive_relative {
        return Err("chemin ambigu ; écrivez un chemin du dossier de travail.".to_string());
    }
    if let Some((_, right)) = value.split_once('=') {
        check_value(env, right)?;
    }
    env.sandbox
        .resolve(value, Access::Write)
        .map(|_| ())
        .map_err(|_| "seuls les fichiers du dossier de travail peuvent être passés à un script.".to_string())
}

/// The last lines of a script's output, never more than about twice what is returned.
struct OutputTail {
    lines: VecDeque<String>,
    chars: usize,
    dropped: bool,
}

impl OutputTail {
    fn new() -> OutputTail {
        OutputTail { lines: VecDeque::new(), chars: 0, dropped: false }
    }

    fn push(&mut self, line: &str) {
        let line: String = line.chars().take(MAX_OUTPUT_CHARS).collect();
        self.chars += line.chars().count() + 1;
        self.lines.push_back(line);
        while self.chars > MAX_OUTPUT_CHARS * 2 && self.lines.len() > 1 {
            let gone = self.lines.pop_front().unwrap_or_default();
            self.chars -= gone.chars().count() + 1;
            self.dropped = true;
        }
    }

    fn text(&self) -> String {
        let joined = self.lines.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
        let clipped = clip_output(&joined);
        if self.dropped && !clipped.starts_with("[…") {
            format!("[… début de la sortie omis …]\n{clipped}")
        } else {
            clipped
        }
    }
}

fn run_script(env: &ToolEnv, input: &Value) -> Result<String, String> {
    let script = resolve_script(env, text_arg(input, "script")?)?;
    let args: Vec<String> = match &input["args"] {
        Value::Null => Vec::new(),
        Value::Array(items) => items
            .iter()
            .map(|v| v.as_str().map(str::to_string).ok_or("« args » doit être une liste de textes."))
            .collect::<Result<_, _>>()?,
        _ => return Err("« args » doit être une liste de textes.".to_string()),
    };
    if args.len() > MAX_ARGS || args.iter().any(|a| a.len() > MAX_ARG_CHARS) {
        return Err("Trop d'arguments, ou un argument trop long.".to_string());
    }
    check_args(env, &args)?;
    let timeout = number_arg(input, "timeout_seconds", DEFAULT_TIMEOUT_SECS)?.clamp(1, MAX_TIMEOUT_SECS);

    let spec = script_spec(&env.python, &script, args, env.sandbox.workspace(), timeout)?;
    let mut tail = OutputTail::new();
    let result = runner::run(&spec, &env.cancel, |line| tail.push(line));
    let output = tail.text();
    match result {
        Ok(()) if output.is_empty() => Ok("(aucune sortie, terminé sans erreur)".to_string()),
        Ok(()) => Ok(output),
        Err(e) if e == CANCELLED => Err(CANCELLED.to_string()),
        Err(e) => Err(format!("{}\n{output}", e.split(" : ").next().unwrap_or(&e))),
    }
}

/// How a Python script is started: a clean environment, a home folder inside the working
/// folder, and no network.
pub fn script_spec(python: &Path, script: &Path, args: Vec<String>, workspace: &Path, timeout_secs: u64) -> Result<Spec, String> {
    let home = workspace.join(SCRIPT_HOME);
    fs::create_dir_all(&home).map_err(|e| format!("Impossible de préparer le dossier de travail : {e}"))?;
    let home = home.to_string_lossy().into_owned();
    let mut spec = Spec::new(python)
        .arg(script)
        .args(args)
        .cwd(workspace)
        .clean_env()
        .env("HOME", home.clone())
        .env("USERPROFILE", home.clone())
        .env("APPDATA", home.clone())
        .env("LOCALAPPDATA", home)
        .env("NO_PROXY", "")
        // Windows looks for a program started by name in the current folder first; the working
        // folder is the AI's, so it must not be searched.
        .env("NoDefaultCurrentDirectoryInExePath", "1")
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .timeout(Duration::from_secs(timeout_secs));
    for variable in PROXY_VARIABLES {
        spec = spec.env(variable, NO_NETWORK_PROXY);
    }
    Ok(spec)
}

/// Keeps the end of a long output: that is where errors and summaries are.
fn clip_output(text: &str) -> String {
    let count = text.chars().count();
    if count <= MAX_OUTPUT_CHARS {
        return text.to_string();
    }
    let tail: String = text.chars().skip(count - MAX_OUTPUT_CHARS).collect();
    format!("[… début de la sortie omis …]\n{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _tmp: tempfile::TempDir,
        env: ToolEnv,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        std::fs::create_dir_all(root.join("skill/scripts/confirm_ui")).unwrap();
        std::fs::write(root.join("skill/SKILL.md"), "# Skill\nline2\nline3").unwrap();
        // Stand-ins that carry the names of real, allowed scripts.
        std::fs::write(root.join("skill/scripts/total_md_split.py"), "print('hello from skill')").unwrap();
        std::fs::write(root.join("skill/scripts/finalize_svg.py"), "import sys\nprint('about to fail')\nsys.exit(3)").unwrap();
        std::fs::write(
            root.join("skill/scripts/text_measure.py"),
            "import os\nfor k in sorted(os.environ):\n    print(k + '=' + os.environ[k])",
        )
        .unwrap();
        std::fs::write(root.join("skill/scripts/confirm_ui/server.py"), "print('x')").unwrap();
        std::fs::write(root.join("skill/scripts/image_gen.py"), "print('x')").unwrap();
        std::fs::write(root.join("skill/scripts/planted.py"), "print('planted')").unwrap();
        std::fs::write(root.join("secret.txt"), "top secret").unwrap();
        let sandbox = Sandbox::new(&root.join("work"), &root.join("skill")).unwrap();
        let python = which_python();
        Fixture { _tmp: tmp, env: ToolEnv::new(sandbox, python, CancelToken::default()) }
    }

    fn which_python() -> PathBuf {
        PathBuf::from(if cfg!(windows) { "python" } else { "python3" })
    }

    fn call(f: &Fixture, name: &str, input: Value) -> Result<String, String> {
        execute(&f.env, name, &input)
    }

    #[test]
    fn declares_four_tools_with_eager_streaming() {
        let defs = definitions();

        let names: Vec<_> = defs.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["read_file", "write_file", "list_dir", "run_script"]);
        assert!(defs.as_array().unwrap().iter().all(|t| t["eager_input_streaming"] == true));
    }

    #[test]
    fn writes_then_reads_a_file_and_creates_folders() {
        let f = fixture();

        call(&f, "write_file", json!({"path": "projects/d/svg_output/01.svg", "content": "<svg/>"})).unwrap();
        let back = call(&f, "read_file", json!({"path": "projects/d/svg_output/01.svg"})).unwrap();

        assert_eq!(back, "<svg/>");
    }

    #[test]
    fn reads_a_range_of_lines_and_says_what_is_left() {
        let f = fixture();
        let skill_md = f.env.sandbox.skill().join("SKILL.md");

        let out = call(&f, "read_file", json!({"path": skill_md.to_str().unwrap(), "offset": 2, "limit": 1})).unwrap();

        assert!(out.starts_with("line2"), "{out}");
        assert!(out.contains("sur 3"), "{out}");
    }

    #[test]
    fn refuses_files_outside_the_sandbox_and_writing_in_the_skill() {
        let f = fixture();
        let secret = f.env.sandbox.workspace().parent().unwrap().join("secret.txt");
        let skill_md = f.env.sandbox.skill().join("SKILL.md");

        assert!(call(&f, "read_file", json!({"path": secret.to_str().unwrap()})).is_err());
        assert!(call(&f, "write_file", json!({"path": "../evil.txt", "content": "x"})).is_err());
        assert!(call(&f, "write_file", json!({"path": skill_md.to_str().unwrap(), "content": "x"})).is_err());
    }

    #[test]
    fn rejects_binary_files_and_oversized_writes() {
        let f = fixture();
        std::fs::write(f.env.sandbox.workspace().join("b.bin"), [0u8, 1, 2, 3]).unwrap();

        assert!(call(&f, "read_file", json!({"path": "b.bin"})).unwrap_err().contains("binaire"));
        let big = "x".repeat(MAX_WRITE_BYTES + 1);
        assert!(call(&f, "write_file", json!({"path": "big.txt", "content": big})).is_err());
    }

    #[test]
    fn reports_a_missing_argument_in_plain_words() {
        let f = fixture();

        let err = call(&f, "write_file", json!({"path": "a.txt"})).unwrap_err();

        assert!(err.contains("content"), "{err}");
    }

    #[test]
    fn lists_a_folder_with_slashes_on_folders() {
        let f = fixture();
        std::fs::create_dir_all(f.env.sandbox.workspace().join("sub")).unwrap();
        std::fs::write(f.env.sandbox.workspace().join("a.txt"), "x").unwrap();

        let out = call(&f, "list_dir", json!({"path": "."})).unwrap();

        assert_eq!(out, "a.txt\nsub/");
    }

    #[test]
    fn unknown_tools_are_reported() {
        assert!(call(&fixture(), "rm_rf", json!({})).is_err());
    }

    const HELLO: &str = "total_md_split.py";

    fn run_with(f: &Fixture, args: &[&str]) -> Result<String, String> {
        call(f, "run_script", json!({"script": HELLO, "args": args}))
    }

    #[test]
    fn runs_a_skill_script_by_short_name_or_by_scripts_path() {
        let f = fixture();

        let short = call(&f, "run_script", json!({"script": HELLO})).unwrap();
        let long = call(&f, "run_script", json!({"script": format!("skills/ppt-master/scripts/{HELLO}")})).unwrap();

        assert_eq!(short, "hello from skill");
        assert_eq!(long, "hello from skill");
    }

    #[test]
    fn a_failing_script_returns_its_output_and_the_exit_code() {
        let f = fixture();

        let err = call(&f, "run_script", json!({"script": "finalize_svg.py"})).unwrap_err();

        assert!(err.contains("code 3"), "{err}");
        assert!(err.contains("about to fail"), "{err}");
    }

    #[test]
    fn only_listed_scripts_can_run() {
        let f = fixture();
        std::fs::write(f.env.sandbox.workspace().join("mine.py"), "print('mine')").unwrap();
        let absolute = f.env.sandbox.workspace().join("mine.py");

        for script in [
            "mine.py",
            absolute.to_str().unwrap(),
            "../SKILL.md",
            "missing.py",
            // Present in the skill folder, but not a script a deck needs.
            "planted.py",
            "image_gen.py",
            "confirm_ui/server.py",
            "../scripts/total_md_split.py",
        ] {
            let err = call(&f, "run_script", json!({"script": script})).unwrap_err();
            assert!(err.contains("pas disponible"), "{script}: {err}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_listed_name_that_is_a_link_to_another_file_does_not_run() {
        let f = fixture();
        let scripts = f.env.sandbox.skill().join("scripts");
        std::os::unix::fs::symlink(scripts.join("confirm_ui/server.py"), scripts.join("slide_roster.py")).unwrap();

        assert!(call(&f, "run_script", json!({"script": "slide_roster.py"})).is_err());
    }

    #[test]
    fn ordinary_arguments_are_accepted() {
        let f = fixture();
        let inside = f.env.sandbox.workspace().join("projects/a");

        for args in [
            vec!["init", "demo", "--quick-generate", "--dir", inside.to_str().unwrap()],
            vec!["projects/a", "--stage", "final", "--json"],
            vec!["in.md", "-o", "out/result.md", "-t", "pdf"],
            vec!["--output=out/deck.pptx"],
            vec!["calibrate", "projects/a", "--role", "title:Arial:32", "--sample", "Résultats 2025/2026... suite"],
            vec!["--bg", "#00FF00", "--scale", "-0.5", "-3"],
            vec!["--"],
        ] {
            assert!(run_with(&f, &args).is_ok(), "{args:?}: {:?}", run_with(&f, &args));
        }
    }

    #[test]
    fn arguments_cannot_name_files_outside_the_working_folder() {
        let f = fixture();
        let outside = f.env.sandbox.workspace().parent().unwrap().join("secret.txt");
        let outside = outside.to_str().unwrap();
        let attached = format!("-o{outside}");
        let long = format!("--output={outside}");
        let positional = format!("out={outside}");

        for args in [
            vec![outside],
            vec!["-o", outside],
            // The forms the first version let through.
            vec![attached.as_str()],
            vec!["-o/etc/x"],
            vec!["-xyz/etc/x"],
            vec![long.as_str()],
            vec![positional.as_str()],
            vec!["--out=../../x.pptx"],
            vec![".."],
            vec!["a/../../b"],
            vec!["..\\x"],
            vec!["~"],
            vec!["~/.ssh/id_rsa"],
            vec!["@/etc/passwd"],
            vec!["C:secret.txt"],
            vec!["--bad name=x"],
        ] {
            let err = run_with(&f, &args).unwrap_err();
            assert!(err.contains("refusé"), "{args:?}: {err}");
        }
    }

    #[test]
    fn the_skill_folder_cannot_be_given_to_a_script() {
        let f = fixture();
        let in_skill = f.env.sandbox.skill().join("scripts/evil.py");
        let long = format!("--output={}", in_skill.display());

        assert!(run_with(&f, &[in_skill.to_str().unwrap()]).is_err());
        assert!(run_with(&f, &[long.as_str()]).is_err());
        assert!(run_with(&f, &["-o", in_skill.to_str().unwrap()]).is_err());
    }

    #[test]
    fn web_addresses_are_refused() {
        let f = fixture();

        for address in ["https://example.com/a?b=c", "http://127.0.0.1:8080/", "file:///etc/passwd", "--url=https://example.com"] {
            let err = run_with(&f, &[address]).unwrap_err();
            assert!(err.contains("refusé"), "{address}: {err}");
        }
    }

    #[test]
    fn scripts_do_not_see_the_users_environment() {
        let f = fixture();
        // SAFETY: the test only adds a variable; nothing else reads it.
        unsafe { std::env::set_var("PPTM_TEST_SECRET_TOKEN", "leak-me") };

        let seen = call(&f, "run_script", json!({"script": "text_measure.py"})).unwrap();

        assert!(!seen.contains("PPTM_TEST_SECRET_TOKEN") && !seen.contains("leak-me"), "{seen}");
        let home = f.env.sandbox.workspace().join(SCRIPT_HOME);
        assert!(seen.contains(&format!("HOME={}", home.display())), "{seen}");
        assert!(seen.contains(&format!("HTTPS_PROXY={NO_NETWORK_PROXY}")), "{seen}");
        assert!(seen.lines().any(|l| l.starts_with("PATH=")), "{seen}");
    }

    #[test]
    fn program_files_cannot_be_written() {
        let f = fixture();

        for name in ["pandoc.exe", "ffprobe.EXE", "run.bat", "x.cmd", "a.ps1", "site.pth"] {
            assert!(call(&f, "write_file", json!({"path": name, "content": "x"})).is_err(), "{name}");
            assert!(!f.env.sandbox.workspace().join(name).exists());
        }
        assert!(call(&f, "write_file", json!({"path": "page.svg", "content": "<svg/>"})).is_ok());
    }

    #[test]
    fn stops_writing_after_the_total_limit() {
        let f = fixture();
        f.env.written.store(MAX_TOTAL_WRITE_BYTES - 5, Ordering::SeqCst);

        assert!(call(&f, "write_file", json!({"path": "a.txt", "content": "12345"})).is_ok());
        let err = call(&f, "write_file", json!({"path": "b.txt", "content": "x"})).unwrap_err();

        assert!(err.contains("Limite"), "{err}");
        assert!(!f.env.sandbox.workspace().join("b.txt").exists());
    }

    #[test]
    fn a_flood_of_output_is_not_kept_in_memory() {
        let mut tail = OutputTail::new();
        for i in 0..200_000 {
            tail.push(&format!("line {i} {}", "x".repeat(50)));
        }

        assert!(tail.chars <= MAX_OUTPUT_CHARS * 2 + 100);
        let text = tail.text();
        assert!(text.starts_with("[… début") && text.ends_with(&format!("line 199999 {}", "x".repeat(50))));
    }

    #[test]
    fn long_output_keeps_its_end() {
        let text = format!("{}END", "x".repeat(MAX_OUTPUT_CHARS * 2));

        let clipped = clip_output(&text);

        assert!(clipped.ends_with("END"));
        assert!(clipped.starts_with("[… début"));
        assert!(clipped.chars().count() < MAX_OUTPUT_CHARS + 100);
    }
}
