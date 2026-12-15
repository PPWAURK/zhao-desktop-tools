use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::catalog::{Catalog, Page, Slot};
use super::*;
use crate::events::{EventKind, JobEvent};
use crate::fakeapi::{text_events, tool_events, FakeApi, Reply};
use crate::layout::Marker;

/// A stand-in for `template_tool.py build`: the deck it writes holds the plan it was given.
const FAKE_TOOL: &str = r#"
import sys, zipfile
mode, template, plan, out = sys.argv[1:5]
text = open(plan, encoding="utf-8").read()
if "FAIL" in text:
    print("noise")
    print("La zone 99 n'existe pas sur la page 1 du modèle.")
    sys.exit(2)
with zipfile.ZipFile(out, "w") as z:
    z.writestr("[Content_Types].xml", "<Types/>")
    z.writestr("ppt/slides/_rels/slide1.xml.rels", "<Relationships/>")
    z.writestr("plan.json", text)
"#;

/// A stand-in for the skill's converter.
const FAKE_CONVERTER: &str = r#"
import sys, os
source, out = sys.argv[1], sys.argv[3]
if "--no-images" in sys.argv and not source.endswith(".pdf"):
    print("[ERROR] Image extraction flags are supported only for PDFs")
    sys.exit(2)
os.makedirs(os.path.dirname(out), exist_ok=True)
open(out, "w", encoding="utf-8").write("converti depuis " + os.path.basename(source))
"#;

struct Fixture {
    tmp: tempfile::TempDir,
    layout: Layout,
    sources: Sources,
    tool: PathBuf,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("Support/data"));
    fs::create_dir_all(layout.skill_dir().join("scripts")).unwrap();
    fs::write(layout.skill_dir().join("scripts/source_to_md.py"), FAKE_CONVERTER).unwrap();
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
    let tool = tmp.path().join("template_tool.py");
    fs::write(&tool, FAKE_TOOL).unwrap();
    Fixture { tmp, layout, sources, tool }
}

fn slot(id: u64, capacity: usize) -> Slot {
    Slot { id, name: String::new(), sample: vec!["exemple".into()], paragraphs: 1, spaced: false, capacity, capacity_cjk: capacity / 2, offscreen: false }
}

fn catalog() -> Catalog {
    Catalog { version: 7, images: serde_json::Value::Null, slides: vec![Page { index: 1, name: String::new(), pictures: 1, layout: serde_json::Value::Null, photos: Vec::new(), slots: vec![slot(4, 30), slot(7, 60)] }] }
}

fn request(f: &Fixture, api: &FakeApi, brief: &str, files: Vec<PathBuf>) -> FillRequest {
    FillRequest {
        layout: f.layout.clone(),
        sources: f.sources.clone(),
        python: PathBuf::from(if cfg!(windows) { "python" } else { "python3" }),
        tool: f.tool.clone(),
        template: f.tmp.path().join("template.pptx"),
        catalog: catalog(),
        base_url: api.base_url.clone(),
        api_key: "sk-ant-test".into(),
        model: Model::Sonnet,
        brief: brief.into(),
        files,
        projects_dir: f.tmp.path().join("Documents/PPT Master/Projets"),
        output_dir: f.tmp.path().join("Documents/PPT Master"),
        max_cost_usd: MAX_COST_USD,
        polish: true,
    }
}

fn emitter() -> (Emitter, Arc<Mutex<Vec<JobEvent>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    (Emitter::new("deck", Arc::new(move |e| sink.lock().unwrap().push(e))), seen)
}

fn submit(plan: serde_json::Value) -> Reply {
    Reply::sse(tool_events(&[("t1", "submit_deck", plan)], 1000, 200))
}

fn good_plan() -> serde_json::Value {
    json!({"slides": [{"source": 1, "texts": {"4": "Bilan RH", "7": "Quinze pages"}}]})
}

fn note(path: &Path, text: &str) -> PathBuf {
    fs::write(path, text).unwrap();
    path.to_path_buf()
}

fn plan_in(deck: &Path) -> String {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(fs::File::open(deck).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("plan.json").unwrap().read_to_string(&mut text).unwrap();
    text
}

#[tokio::test]
async fn one_request_fills_the_template_and_saves_the_deck() {
    let f = fixture();
    let api = FakeApi::start(vec![submit(good_plan())]).await;
    let (emit, seen) = emitter();
    let doc = note(&f.tmp.path().join("rapport.md"), "Le recrutement a progressé.");

    let saved = fill(request(&f, &api, "Bilan RH\nmois de juin", vec![doc]), &CancelToken::default(), &emit).await.unwrap();

    assert_eq!(saved, f.tmp.path().join("Documents/PPT Master/Bilan RH.pptx"));
    assert!(plan_in(&saved).contains("Bilan RH"));
    let requests = api.requests();
    assert_eq!(requests.len(), 1);
    let body = requests[0].json();
    assert_eq!(body["model"], "claude-sonnet-5-5");
    assert_eq!(body["output_config"]["effort"], "medium");
    assert_eq!(body["tools"][0]["name"], "submit_deck");
    let sent = body["messages"][0]["content"].as_str().unwrap();
    assert!(sent.contains("zone 4") && sent.contains("mois de juin") && sent.contains("Le recrutement a progressé."), "{sent}");
    assert!(!f.tmp.path().join("Documents/PPT Master/Projets/Bilan RH").exists(), "the working folder is removed");
    let events = seen.lock().unwrap();
    assert!(events.iter().any(|e| e.kind == EventKind::Done));
}

#[tokio::test]
async fn the_model_is_told_to_polish_or_to_keep_the_wording() {
    let f = fixture();
    let api = FakeApi::start(vec![submit(good_plan()), submit(good_plan())]).await;

    let mut polished = request(&f, &api, "Bilan", vec![]);
    polished.polish = true;
    fill(polished, &CancelToken::default(), &emitter().0).await.unwrap();
    let mut kept = request(&f, &api, "Bilan", vec![]);
    kept.polish = false;
    fill(kept, &CancelToken::default(), &emitter().0).await.unwrap();

    let systems: Vec<String> = api.requests().iter().map(|r| r.json()["system"].as_str().unwrap().to_string()).collect();
    assert!(systems[0].contains("rough draft") && !systems[0].contains("{WORDING}"));
    assert!(systems[1].contains("Keep the user's wording") && !systems[1].contains("rough draft"));
}

#[tokio::test]
async fn other_documents_go_through_the_converter() {
    let f = fixture();
    let api = FakeApi::start(vec![submit(good_plan())]).await;
    let doc = note(&f.tmp.path().join("budget.docx"), "binaire");

    fill(request(&f, &api, "Budget", vec![doc]), &CancelToken::default(), &emitter().0).await.unwrap();

    let body = api.requests()[0].json();
    assert!(body["messages"][0]["content"].as_str().unwrap().contains("converti depuis budget.docx"));
}

#[tokio::test]
async fn a_plan_that_does_not_fit_is_sent_back_once() {
    let f = fixture();
    let missing = json!({"slides": [{"source": 1, "texts": {"4": "Titre"}}]});
    let api = FakeApi::start(vec![submit(missing), submit(good_plan())]).await;

    let saved = fill(request(&f, &api, "Bilan", vec![]), &CancelToken::default(), &emitter().0).await.unwrap();

    assert!(plan_in(&saved).contains("Quinze pages"));
    let requests = api.requests();
    assert_eq!(requests.len(), 2);
    let second = requests[1].json();
    let last = second["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["content"][0]["type"], "tool_result");
    assert_eq!(last["content"][0]["is_error"], true);
    assert!(last["content"][0]["content"].as_str().unwrap().contains("zone 7"));
}

#[tokio::test]
async fn it_gives_up_after_three_bad_plans() {
    let f = fixture();
    let bad = json!({"slides": [{"source": 9, "texts": {}}]});
    let api = FakeApi::start(vec![submit(bad.clone()), submit(bad.clone()), submit(bad)]).await;

    let error = fill(request(&f, &api, "Bilan", vec![]), &CancelToken::default(), &emitter().0).await.unwrap_err();

    assert!(error.contains("la page 9"), "{error}");
    assert_eq!(api.requests().len(), 3);
}

#[tokio::test]
async fn an_answer_without_a_plan_is_asked_for_again() {
    let f = fixture();
    let api = FakeApi::start(vec![Reply::sse(text_events("Voici ce que je ferais…", 100, 20)), submit(good_plan())]).await;

    let saved = fill(request(&f, &api, "Bilan", vec![]), &CancelToken::default(), &emitter().0).await.unwrap();

    assert!(saved.is_file());
    let second = api.requests()[1].json();
    assert!(second["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().contains("submit_deck"));
}

#[tokio::test]
async fn the_scripts_own_message_is_shown_when_the_build_fails() {
    let f = fixture();
    let api = FakeApi::start(vec![submit(json!({"slides": [{"source": 1, "texts": {"4": "FAIL", "7": "x"}}]}))]).await;

    let error = fill(request(&f, &api, "Bilan", vec![]), &CancelToken::default(), &emitter().0).await.unwrap_err();

    assert_eq!(error, "La zone 99 n'existe pas sur la page 1 du modèle.");
}

#[tokio::test]
async fn a_brief_is_required_and_nothing_is_sent_without_one() {
    let f = fixture();
    let api = FakeApi::start(vec![]).await;

    let error = fill(request(&f, &api, "  ", vec![]), &CancelToken::default(), &emitter().0).await.unwrap_err();

    assert!(error.contains("Décrivez"), "{error}");
    assert!(api.requests().is_empty());
}

#[tokio::test]
async fn too_long_documents_are_cut_and_the_user_is_told() {
    let f = fixture();
    let api = FakeApi::start(vec![submit(good_plan())]).await;
    let (emit, seen) = emitter();
    let doc = note(&f.tmp.path().join("long.txt"), &"mot ".repeat(MAX_SOURCE_CHARS / 2));

    fill(request(&f, &api, "Long", vec![doc]), &CancelToken::default(), &emit).await.unwrap();

    let sent = api.requests()[0].json()["messages"][0]["content"].as_str().unwrap().len();
    assert!(sent < MAX_SOURCE_CHARS + 5_000, "{sent}");
    let done = seen.lock().unwrap().iter().find(|e| e.kind == EventKind::Done).unwrap().message.clone();
    assert!(done.contains("n'a pas été prise en compte"), "{done}");
}

fn typed(source: usize, texts: &[(&str, &[&str])]) -> pages::PageInput {
    pages::PageInput {
        source,
        texts: texts.iter().map(|(id, lines)| (id.to_string(), lines.iter().map(|l| l.to_string()).collect())).collect(),
        pictures: Default::default(),
    }
}

fn pages_request(f: &Fixture, pages: Vec<pages::PageInput>) -> pages::PagesRequest {
    pages::PagesRequest {
        layout: f.layout.clone(),
        sources: f.sources.clone(),
        python: PathBuf::from(if cfg!(windows) { "python" } else { "python3" }),
        tool: f.tool.clone(),
        template: f.tmp.path().join("template.pptx"),
        catalog: catalog(),
        projects_dir: f.tmp.path().join("Documents/PPT Master/Projets"),
        output_dir: f.tmp.path().join("Documents/PPT Master"),
        title: "Réunion du lundi".into(),
        pages,
    }
}

#[tokio::test]
async fn typed_pages_become_a_deck_without_any_request_to_claude() {
    let f = fixture();
    let pages = vec![typed(1, &[("4", &["Bonjour"]), ("7", &["Un", "Deux"])])];

    let saved = pages::build(pages_request(&f, pages), &CancelToken::default()).await.unwrap();

    assert_eq!(saved, f.tmp.path().join("Documents/PPT Master/Réunion du lundi.pptx"));
    assert!(plan_in(&saved).contains("Bonjour") && plan_in(&saved).contains("Deux"));
    assert!(!f.tmp.path().join("Documents/PPT Master/Projets/Réunion du lundi").exists());
}

#[tokio::test]
async fn a_text_longer_than_its_box_is_still_built_and_an_unfilled_box_is_not() {
    let f = fixture();
    let long = "x".repeat(500);
    let long_text = [long.as_str()];
    let built = pages::build(pages_request(&f, vec![typed(1, &[("4", &long_text), ("7", &[""])])]), &CancelToken::default()).await;
    assert!(built.is_ok(), "{built:?}");

    let error = pages::build(pages_request(&f, vec![typed(1, &[("4", &["seul"])])]), &CancelToken::default()).await.unwrap_err();
    assert!(error.contains("zone 7"), "{error}");
    let error = pages::build(pages_request(&f, vec![]), &CancelToken::default()).await.unwrap_err();
    assert!(error.contains("aucune page"), "{error}");
}

fn polish_request(f: &Fixture, api: &FakeApi, pages: Vec<pages::PageInput>) -> pages::PolishRequest {
    let _ = f;
    pages::PolishRequest {
        claude: Claude::new(&api.base_url, "sk-ant-test").unwrap(),
        model: Model::Sonnet,
        max_cost_usd: MAX_COST_USD,
        catalog: catalog(),
        pages,
    }
}

#[tokio::test]
async fn polishing_returns_the_same_pages_with_new_texts() {
    let f = fixture();
    let better = json!({"slides": [{"source": 1, "texts": {"4": "Bilan clair", "7": ["Point net", "Autre point"]}}]});
    let api = FakeApi::start(vec![submit(better)]).await;
    let pages = vec![typed(1, &[("4", &["bilan pas clair"]), ("7", &["point"])])];

    let (improved, usage) = pages::polish(polish_request(&f, &api, pages), &CancelToken::default()).await.unwrap();

    assert_eq!(improved[0].texts["4"], ["Bilan clair"]);
    assert_eq!(improved[0].texts["7"], ["Point net", "Autre point"]);
    assert!(usage.total_tokens() > 0);
    let sent = api.requests()[0].json()["messages"][0]["content"].as_str().unwrap().to_string();
    assert!(sent.contains("bilan pas clair") && sent.contains("zone 4"), "{sent}");
}

#[tokio::test]
async fn polishing_that_changes_the_pages_is_refused() {
    let f = fixture();
    let two = json!({"slides": [
        {"source": 1, "texts": {"4": "a", "7": "b"}},
        {"source": 1, "texts": {"4": "c", "7": "d"}}
    ]});
    let api = FakeApi::start(vec![submit(two)]).await;
    let pages = vec![typed(1, &[("4", &["a"]), ("7", &["b"])])];

    let error = pages::polish(polish_request(&f, &api, pages), &CancelToken::default()).await.unwrap_err();

    assert!(error.contains("changé l'ordre ou le nombre"), "{error}");
    assert!(pages::polish(polish_request(&f, &api, vec![]), &CancelToken::default()).await.is_err());
}

#[test]
fn the_plan_built_carries_the_pictures_but_the_one_shown_to_claude_does_not() {
    let mut page = typed(1, &[("4", &["Titre"])]);
    page.pictures.insert("12".to_string(), "/Users/someone/private/photo.jpg".to_string());
    let build = pages::plan_of(std::slice::from_ref(&page));
    let shown = pages::texts_plan_of(std::slice::from_ref(&page));
    assert_eq!(build["slides"][0]["pictures"]["12"], "/Users/someone/private/photo.jpg");
    assert!(!shown.to_string().contains("private"), "{shown}");
}

#[test]
fn the_user_is_told_which_pages_have_an_empty_photo_place() {
    assert_eq!(super::photo_note(&[]), "");
    assert!(super::photo_note(&[3]).starts_with("La page 3 a une place de photo vide"));
    assert!(super::photo_note(&[2, 5]).starts_with("Les pages 2, 5 ont une place de photo vide"));
}
