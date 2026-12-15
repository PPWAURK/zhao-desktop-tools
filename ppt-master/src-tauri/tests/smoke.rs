//! End to end with the real internet: installs uv, PPT Master and Python into a temporary folder,
//! builds the sample deck and opens it, then builds it again through the tools the AI uses (the
//! same checks, the same stripped environment, no AI involved). Slow (downloads a few hundred MB), so it only runs when
//! asked: `cargo test -- --ignored`. The GitHub workflow runs it on Windows and macOS.

use std::sync::{Arc, Mutex};

use ppt_master_lib::agent::sandbox::Sandbox;
use ppt_master_lib::agent::tools::{self, ToolEnv};
use ppt_master_lib::cancel::CancelToken;
use ppt_master_lib::events::{Emitter, EventKind, JobEvent};
use ppt_master_lib::installer::{self, Installer, Sources};
use ppt_master_lib::layout::Layout;
use ppt_master_lib::runner::{self, Spec};
use ppt_master_lib::sample::{self, SampleRequest};

const SLIDES_IN_SAMPLE: &str = "6";

fn recorder() -> (ppt_master_lib::events::Reporter, Arc<Mutex<Vec<JobEvent>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    (Arc::new(move |event| sink.lock().unwrap().push(event)), seen)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads several hundred MB; run with --ignored"]
async fn installs_and_builds_the_sample_deck() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("ppt"));
    let sources = Sources::pinned().expect("this computer is supported");

    // 1. Install everything.
    let (reporter, events) = recorder();
    let emit = Emitter::new("install", reporter);
    Installer::new(layout.clone(), sources.clone(), CancelToken::default(), emit)
        .expect("HTTP client")
        .install()
        .await
        .unwrap_or_else(|e| panic!("installation failed: {e}"));
    assert!(installer::status(&layout, Some(&sources)).ready);
    assert_eq!(events.lock().unwrap().last().unwrap().kind, EventKind::Done);
    eprintln!("installed: {} MB", installer::status(&layout, Some(&sources)).size_bytes / 1_048_576);

    // 2. Build the sample deck.
    let (reporter, _) = recorder();
    let sample_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/sample-project");
    let request = SampleRequest {
        layout: layout.clone(),
        sources,
        sample_dir: sample_dir.clone(),
        output_dir: tmp.path().join("Documents").join("PPT Master"),
    };
    let emit = Emitter::new("sample", reporter);
    let deck = tokio::task::spawn_blocking(move || sample::build(&request, &CancelToken::default(), &emit))
        .await
        .unwrap()
        .unwrap_or_else(|e| panic!("sample failed: {e}"));
    assert!(deck.is_file(), "{}", deck.display());

    // 3. Open the deck with python-pptx and count the slides.
    let count = Spec::new(layout.python_exe())
        .env("PYTHONUTF8", "1")
        .args(["-c", "import sys, pptx; print(len(pptx.Presentation(sys.argv[1]).slides))"])
        .arg(&deck);
    let mut output = Vec::new();
    runner::run(&count, &CancelToken::default(), |line| output.push(line.trim().to_string())).unwrap();
    assert_eq!(output.last().map(String::as_str), Some(SLIDES_IN_SAMPLE), "{output:?}");

    // 4. The same deck through the AI's tools: real scripts, checked arguments, no user environment.
    let workspace = tmp.path().join("Documents").join("PPT Master").join("Projets").join("essai");
    std::fs::create_dir_all(&workspace).unwrap();
    let sandbox = Sandbox::new(&workspace, &layout.skill_dir()).unwrap();
    let env = ToolEnv::new(sandbox, layout.python_exe(), CancelToken::default());
    let projects = env.sandbox.workspace().join("projects");
    let run = |script: &str, args: Vec<String>| {
        tools::execute(&env, "run_script", &serde_json::json!({"script": script, "args": args}))
            .unwrap_or_else(|e| panic!("{script} failed: {e}"))
    };
    let text = |value: &str| value.to_string();

    run("attribution_guard.py", vec![]);
    run("project_manager.py", vec![text("init"), text("demo"), text("--quick-generate"), text("--dir"), projects.to_string_lossy().into_owned()]);
    let project = std::fs::read_dir(&projects).unwrap().flatten().next().expect("a project folder").path();
    sample::copy_project(&sample_dir, &project).unwrap();
    let project_arg = project.to_string_lossy().into_owned();
    run("finalize_svg.py", vec![project_arg.clone()]);
    run(
        "svg_quality_checker.py",
        ["--quick-generate", "--canonical-authoring", "--stage", "final", "--json"]
            .iter()
            .map(|flag| text(flag))
            .fold(vec![project_arg.clone()], |mut all, flag| {
                all.push(flag);
                all
            }),
    );
    run("svg_to_pptx.py", vec![project_arg, text("--quick-generate"), text("--no-notes")]);

    let exported: Vec<_> = std::fs::read_dir(project.join("exports"))
        .expect("the exporter writes into exports/")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "pptx"))
        .collect();
    assert_eq!(exported.len(), 1, "{exported:?}");

    // A script outside the list, and a path outside the working folder, are refused for real.
    let refused = |script: &str, args: &[&str]| {
        tools::execute(&env, "run_script", &serde_json::json!({"script": script, "args": args})).is_err()
    };
    assert!(refused("image_gen.py", &["--help"]));
    assert!(refused("update_repo.py", &[]));
    let outside = tmp.path().join("outside.md").to_string_lossy().into_owned();
    assert!(refused("source_to_md.py", &["x.md", &format!("-o{outside}")]));
    assert!(!tmp.path().join("outside.md").exists());

    // 5. A template: read its pages, then build a deck from copies of them.
    let work = tmp.path().join("template");
    std::fs::create_dir_all(&work).unwrap();
    let python = |code: &str, args: Vec<String>| {
        let spec = Spec::new(layout.python_exe()).env("PYTHONUTF8", "1").arg("-c").arg(code).args(args);
        let mut lines = Vec::new();
        runner::run(&spec, &CancelToken::default(), |line| lines.push(line.trim().to_string()))
            .unwrap_or_else(|e| panic!("{e}: {lines:?}"));
        lines
    };
    let template = work.join("modele.pptx").to_string_lossy().into_owned();
    python(MAKE_TEMPLATE, vec![template.clone()]);
    let tool = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/template_tool.py");
    let tool_arg = tool.to_string_lossy().into_owned();
    let catalog = work.join("catalog.json").to_string_lossy().into_owned();
    python(RUN_TOOL, vec![tool_arg.clone(), "catalog".into(), template.clone(), catalog.clone()]);
    let catalog_text = std::fs::read_to_string(&catalog).unwrap();
    assert!(catalog_text.contains("\"pictures\": 1") && catalog_text.contains("Titre exemple"), "{catalog_text}");
    let plan = work.join("plan.json").to_string_lossy().into_owned();
    std::fs::write(&plan, r#"{"slides":[{"source":2,"texts":{"2":["Un","Deux"]}},{"source":1,"texts":{"3":"Fin"}},{"source":2,"texts":{"2":"Encore"}}]}"#).unwrap();
    let built = work.join("sortie.pptx").to_string_lossy().into_owned();
    python(RUN_TOOL, vec![tool_arg, "build".into(), template, plan, built.clone()]);
    let seen = python(READ_DECK, vec![built]);
    assert_eq!(seen.last().map(String::as_str), Some("3|Un/Deux|Fin|Encore|1"), "{seen:?}");

    // The template that ships with the app is readable too.
    let shipped = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/default_template.pptx");
    let shipped_catalog = work.join("shipped.json").to_string_lossy().into_owned();
    python(RUN_TOOL, vec![tool.to_string_lossy().into_owned(), "catalog".into(), shipped.to_string_lossy().into_owned(), shipped_catalog.clone()]);
    assert_eq!(std::fs::read_to_string(shipped_catalog).unwrap().matches("\"index\"").count(), 11);
}

/// A two-page template: a page with a title and a picture, and a page with a text box.
const MAKE_TEMPLATE: &str = r#"
import io, sys
from pptx import Presentation
from pptx.util import Inches
import struct, zlib
def png():
    raw = b"\x00\xff\x00\x00"
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
deck = Presentation()
blank = deck.slide_layouts[6]
first = deck.slides.add_slide(blank)
first.shapes.add_picture(io.BytesIO(png()), 0, 0, Inches(2), Inches(2))
first.shapes.add_textbox(Inches(3), Inches(1), Inches(4), Inches(1)).text_frame.text = "Titre exemple"
second = deck.slides.add_slide(blank)
box = second.shapes.add_textbox(Inches(1), Inches(1), Inches(6), Inches(3)).text_frame
box.text = "Point un"
box.add_paragraph().text = "Point deux"
deck.save(sys.argv[1])
"#;

const RUN_TOOL: &str = r#"
import runpy, sys
sys.argv = sys.argv[1:]
runpy.run_path(sys.argv[0], run_name="__main__")
"#;

const READ_DECK: &str = r#"
import sys
from pptx import Presentation
deck = Presentation(sys.argv[1])
parts = [str(len(deck.slides))]
for slide in deck.slides:
    texts = [p.text for sh in slide.shapes if sh.has_text_frame for p in sh.text_frame.paragraphs if p.text]
    parts.append("/".join(texts))
pictures = sum(1 for slide in deck.slides for sh in slide.shapes if sh.shape_type == 13)
print("|".join(parts) + "|" + str(pictures))
"#;
