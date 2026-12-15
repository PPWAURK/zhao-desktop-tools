//! What the template's pages hold, as read by `template_tool.py catalog`, and the checks of the
//! plan Claude writes for them.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// A plan may be a little over the size a box was drawn for: the estimate is rough.
const CAPACITY_MARGIN: f64 = 1.25;
pub const MAX_SLIDES: usize = 60;
const MAX_PROBLEMS: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Slot {
    pub id: u64,
    /// The name given to the box in the template; empty when it has none worth showing.
    #[serde(default)]
    pub name: String,
    pub sample: Vec<String>,
    pub paragraphs: usize,
    pub spaced: bool,
    /// About how many Latin characters fit.
    pub capacity: usize,
    /// About how many Chinese, Japanese or Korean characters fit (0 when the catalog predates it).
    #[serde(default)]
    pub capacity_cjk: usize,
    /// Placed outside the page: it belongs to a transition and is never seen on its own.
    #[serde(default)]
    pub offscreen: bool,
}

/// A place on a page for a picture the person chooses (a shape named "Photo ...").
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Photo {
    pub id: u64,
    pub name: String,
    /// Drawn as a circle: the picture is cut to a circle.
    pub round: bool,
    /// Width over height of the place.
    pub ratio: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Page {
    pub index: usize,
    #[serde(default)]
    pub name: String,
    pub pictures: usize,
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub photos: Vec<Photo>,
    /// How the page is drawn (shapes, colours, text styles), for the window's preview. Null in a
    /// catalog read before previews existed.
    #[serde(default)]
    pub layout: Value,
}

impl Slot {
    /// How many characters of `text` the box takes: by the script most of it is written in.
    fn room_for(&self, text: &str) -> usize {
        let total = text.chars().count().max(1);
        let wide = text.chars().filter(|c| is_cjk(*c)).count();
        if wide * 2 > total && self.capacity_cjk > 0 { self.capacity_cjk } else { self.capacity }
    }
}

/// Chinese, Japanese, Korean and full-width characters.
fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{ff00}'..='\u{ffef}')
}

impl Page {
    /// The boxes whose text the plan has to give.
    fn editable(&self) -> impl Iterator<Item = &Slot> {
        self.slots.iter().filter(|slot| !slot.offscreen)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Catalog {
    /// 7 when the pages carry their layout, the photo places and the catalog the small copies of its pictures; 0 for a catalog read by an older version.
    #[serde(default)]
    pub version: u32,
    /// Small copies of the pictures as data URIs, by key, shared by the pages that show them.
    #[serde(default)]
    pub images: Value,
    pub slides: Vec<Page>,
}

/// What the window needs to show and fill the pages.
#[derive(Debug, Clone, Serialize)]
pub struct TemplatePages {
    pub pages: Vec<PageView>,
    pub images: Value,
}

impl Catalog {
    /// Whether the pages can be previewed.
    pub fn has_preview(&self) -> bool {
        self.version >= 7
    }

    pub fn parse(json: &str) -> Result<Catalog, String> {
        let catalog: Catalog = serde_json::from_str(json).map_err(|e| format!("Le catalogue du modèle est illisible : {e}"))?;
        if catalog.slides.is_empty() {
            return Err("Ce modèle ne contient aucune page.".to_string());
        }
        Ok(catalog)
    }

    /// The pages as the model reads them.
    pub fn describe(&self) -> String {
        let mut text = String::new();
        for page in &self.slides {
            let pictures = match page.pictures {
                0 => "sans image".to_string(),
                1 => "1 image".to_string(),
                n => format!("{n} images"),
            };
            // The name says what the page is for (a section title, three figures...): the model cannot see the page.
            let name = if page.name.trim().is_empty() { String::new() } else { format!(" « {} »", page.name.trim()) };
            text.push_str(&format!("Page {}{name} ({pictures})\n", page.index));
            for photo in &page.photos {
                let shape = if photo.round { "ronde" } else { "rectangulaire" };
                text.push_str(&format!("  place de photo « {} » ({shape}) : vide, aucune image ne peut y être mise\n", photo.name));
            }
            let mut editable = page.editable().peekable();
            if editable.peek().is_none() {
                text.push_str("  (aucune zone de texte à remplir)\n");
            }
            for slot in editable {
                let sample = slot.sample.iter().map(|s| format!("« {s} »")).collect::<Vec<_>>().join(" / ");
                let shape = if slot.paragraphs > 1 { format!("{} paragraphes", slot.paragraphs) } else { "1 paragraphe".to_string() };
                let room = if slot.capacity_cjk > 0 {
                    format!("{} caractères latins ou {} caractères chinois au plus", slot.capacity, slot.capacity_cjk)
                } else {
                    format!("{} caractères au plus", slot.capacity)
                };
                text.push_str(&format!("  zone {} : {shape}, {room} ; exemple : {sample}\n", slot.id));
            }
        }
        text
    }

    /// The positions (from 1) of the pages of `plan` that have a place for a photo left without a
    /// picture: the person has to add it in PowerPoint.
    pub fn pages_with_empty_photos(&self, plan: &Value) -> Vec<usize> {
        let Some(slides) = plan["slides"].as_array() else { return Vec::new() };
        let source_of = |entry: &Value| self.slides.iter().find(|p| Some(p.index as u64) == entry["source"].as_u64());
        slides
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let given = entry["pictures"].as_object().map_or(0, |p| p.len());
                source_of(entry).is_some_and(|page| page.photos.len() > given)
            })
            .map(|(position, _)| position + 1)
            .collect()
    }

    /// Checks a plan and returns it in the form the script reads, or every problem found, in
    /// words the model can act on.
    pub fn check_plan(&self, plan: &Value) -> Result<Value, Vec<String>> {
        self.check(plan, true)
    }

    /// The same check, but a text longer than its box is accepted: a person typing sees the
    /// counter and decides.
    pub fn check_plan_lenient(&self, plan: &Value) -> Result<Value, Vec<String>> {
        self.check(plan, false)
    }

    pub fn template_pages(&self) -> TemplatePages {
        TemplatePages { pages: self.views(), images: self.images.clone() }
    }

    /// The pages as the window shows them to someone filling them in.
    pub fn views(&self) -> Vec<PageView> {
        self.slides
            .iter()
            .map(|page| PageView {
                index: page.index,
                name: page.name.clone(),
                pictures: page.pictures,
                layout: page.layout.clone(),
                photos: page.photos.clone(),
                slots: page
                    .editable()
                    .map(|slot| SlotView {
                        id: slot.id,
                        name: slot.name.clone(),
                        sample: slot.sample.clone(),
                        paragraphs: slot.paragraphs,
                        capacity: slot.capacity,
                        capacity_cjk: slot.capacity_cjk,
                    })
                    .collect(),
            })
            .collect()
    }

    fn check(&self, plan: &Value, strict: bool) -> Result<Value, Vec<String>> {
        let mut problems = Vec::new();
        let mut checked = Vec::new();
        let Some(slides) = plan["slides"].as_array().filter(|s| !s.is_empty()) else {
            return Err(vec!["Le plan ne contient aucune page (« slides »).".to_string()]);
        };
        if slides.len() > MAX_SLIDES {
            return Err(vec![format!("Le plan contient {} pages ; le maximum est {MAX_SLIDES}.", slides.len())]);
        }
        for (position, entry) in slides.iter().enumerate() {
            let number = position + 1;
            let source = entry["source"].as_u64().unwrap_or(0) as usize;
            let Some(page) = self.slides.iter().find(|p| p.index == source) else {
                problems.push(format!("Page {number} : la page {source} n'existe pas dans le modèle (1 à {}).", self.slides.len()));
                continue;
            };
            let pictures = check_pictures(page, number, &entry["pictures"]);
            match (check_texts(page, number, &entry["texts"], strict), pictures) {
                (Ok(texts), Ok(pictures)) if pictures.as_object().is_some_and(|p| !p.is_empty()) => {
                    checked.push(json!({"source": source, "texts": texts, "pictures": pictures}))
                }
                (Ok(texts), Ok(_)) => checked.push(json!({"source": source, "texts": texts})),
                (texts, pictures) => {
                    problems.extend(texts.err().unwrap_or_default());
                    problems.extend(pictures.err().unwrap_or_default());
                }
            }
        }
        if problems.is_empty() {
            return Ok(json!({"slides": checked}));
        }
        let hidden = problems.len().saturating_sub(MAX_PROBLEMS);
        problems.truncate(MAX_PROBLEMS);
        if hidden > 0 {
            problems.push(format!("… et {hidden} autres problèmes."));
        }
        Err(problems)
    }
}

/// The pictures of a page: the id of a photo place of the page, and the path of its picture.
fn check_pictures(page: &Page, number: usize, pictures: &Value) -> Result<Value, Vec<String>> {
    let Some(given) = pictures.as_object() else {
        return Ok(Value::Null);
    };
    let mut problems = Vec::new();
    for (key, path) in given {
        if !key.parse::<u64>().is_ok_and(|id| page.photos.iter().any(|p| p.id == id)) {
            problems.push(format!("Page {number} : la page {} du modèle n'a pas de place de photo « {key} ».", page.index));
        } else if path.as_str().is_none_or(|p| p.trim().is_empty()) {
            problems.push(format!("Page {number}, photo {key} : le chemin de l'image est vide."));
        }
    }
    if problems.is_empty() { Ok(pictures.clone()) } else { Err(problems) }
}

fn check_texts(page: &Page, number: usize, texts: &Value, strict: bool) -> Result<Value, Vec<String>> {
    let mut problems = Vec::new();
    let Some(given) = texts.as_object() else {
        return Err(vec![format!("Page {number} : « texts » doit associer chaque zone à son texte.")]);
    };
    let mut seen = BTreeSet::new();
    for (key, value) in given {
        let slot = key.parse::<u64>().ok().and_then(|id| page.editable().find(|s| s.id == id));
        let Some(slot) = slot else {
            problems.push(format!("Page {number} : la page {} du modèle n'a pas de zone « {key} ».", page.index));
            continue;
        };
        seen.insert(slot.id);
        let items: Vec<&str> = match value {
            Value::String(one) => vec![one.as_str()],
            Value::Array(list) if list.iter().all(Value::is_string) => list.iter().filter_map(Value::as_str).collect(),
            _ => {
                problems.push(format!("Page {number}, zone {key} : le texte doit être un texte ou une liste de textes."));
                continue;
            }
        };
        let joined = items.concat();
        let length = joined.chars().count();
        let room = slot.room_for(&joined);
        let allowed = (room as f64 * CAPACITY_MARGIN).ceil() as usize;
        if strict && length > allowed {
            problems.push(format!(
                "Page {number}, zone {key} : {length} caractères, la zone en accepte {room} au plus pour ce texte. Raccourcissez le texte ou choisissez une page plus grande."
            ));
        }
    }
    for slot in page.editable().filter(|s| !seen.contains(&s.id)) {
        problems.push(format!(
            "Page {number} : la zone {} n'est pas remplie, son texte d'exemple resterait dans la présentation. Donnez-lui un texte (\"\" pour la vider).",
            slot.id
        ));
    }
    if problems.is_empty() { Ok(texts.clone()) } else { Err(problems) }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotView {
    pub id: u64,
    pub name: String,
    pub sample: Vec<String>,
    pub paragraphs: usize,
    pub capacity: usize,
    pub capacity_cjk: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    pub index: usize,
    pub name: String,
    pub pictures: usize,
    pub layout: Value,
    pub photos: Vec<Photo>,
    pub slots: Vec<SlotView>,
}

/// The one tool the model has: it hands in the finished plan.
pub fn tool_definitions() -> Value {
    json!([{
        "name": "submit_deck",
        "description": "Hand in the whole deck: the template pages to use, in order, with the text of every box of each.",
        "eager_input_streaming": true,
        "input_schema": {
            "type": "object",
            "properties": {
                "slides": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "source": {"type": "integer", "description": "Number of the template page to copy."},
                            "texts": {
                                "type": "object",
                                "description": "For each box of that page, its id (as a text) and its new text: a text, or a list of texts for a box with several paragraphs.",
                                "additionalProperties": {"anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]}
                            }
                        },
                        "required": ["source", "texts"]
                    }
                }
            },
            "required": ["slides"]
        }
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(id: u64, capacity: usize) -> Slot {
        Slot { id, name: String::new(), sample: vec!["exemple".into()], paragraphs: 1, spaced: false, capacity, capacity_cjk: capacity / 2, offscreen: false }
    }

    fn catalog() -> Catalog {
        Catalog {
            version: 7,
            images: Value::Null,
            slides: vec![
                Page { index: 1, name: String::new(), pictures: 1, layout: Value::Null, photos: vec![Photo { id: 12, name: "Photo".into(), round: true, ratio: 1.0 }], slots: vec![slot(4, 30), slot(7, 10), Slot { offscreen: true, ..slot(9, 5) }] },
                Page { index: 2, name: String::new(), pictures: 0, layout: Value::Null, photos: Vec::new(), slots: vec![slot(3, 100)] },
            ],
        }
    }

    #[test]
    fn a_picture_for_a_photo_place_is_kept_in_the_plan() {
        let plan = json!({"slides": [{"source": 1, "texts": {"4": "a", "7": "b"}, "pictures": {"12": "/p/photo.jpg"}}]});
        let checked = catalog().check_plan_lenient(&plan).unwrap();
        assert_eq!(checked["slides"][0]["pictures"]["12"], "/p/photo.jpg");
    }

    #[test]
    fn a_page_without_pictures_has_no_pictures_key() {
        let plan = json!({"slides": [{"source": 1, "texts": {"4": "a", "7": "b"}, "pictures": {}}]});
        let checked = catalog().check_plan_lenient(&plan).unwrap();
        assert!(checked["slides"][0].get("pictures").is_none());
    }

    #[test]
    fn a_picture_for_a_place_that_does_not_exist_is_refused() {
        let plan = json!({"slides": [{"source": 2, "texts": {"3": "a"}, "pictures": {"12": "/p/photo.jpg"}}]});
        let problems = catalog().check_plan_lenient(&plan).unwrap_err();
        assert!(problems[0].contains("place de photo"), "{problems:?}");
    }

    #[test]
    fn a_complete_plan_is_accepted_and_keeps_the_hidden_boxes_out() {
        let plan = json!({"slides": [{"source": 1, "texts": {"4": "Titre", "7": ["a", "b"]}}, {"source": 1, "texts": {"4": "x", "7": ""}}]});
        let checked = catalog().check_plan(&plan).unwrap();
        assert_eq!(checked["slides"].as_array().unwrap().len(), 2);
        assert_eq!(checked["slides"][0]["texts"]["7"], json!(["a", "b"]));
    }

    #[test]
    fn a_missing_box_is_named() {
        let plan = json!({"slides": [{"source": 1, "texts": {"4": "Titre"}}]});
        let problems = catalog().check_plan(&plan).unwrap_err();
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("zone 7"), "{problems:?}");
    }

    #[test]
    fn an_unknown_page_or_box_is_refused() {
        let plan = json!({"slides": [{"source": 5, "texts": {}}, {"source": 2, "texts": {"3": "ok", "9": "x"}}]});
        let problems = catalog().check_plan(&plan).unwrap_err();
        assert!(problems.iter().any(|p| p.contains("la page 5")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("« 9 »")), "{problems:?}");
    }

    #[test]
    fn a_hidden_box_cannot_be_written() {
        let plan = json!({"slides": [{"source": 1, "texts": {"4": "a", "7": "b", "9": "c"}}]});
        assert!(catalog().check_plan(&plan).unwrap_err()[0].contains("« 9 »"));
    }

    #[test]
    fn a_text_far_over_the_box_is_refused_but_a_small_excess_is_not() {
        let long = "x".repeat(60);
        let plan = json!({"slides": [{"source": 1, "texts": {"4": long, "7": "y".repeat(12)}}]});
        let problems = catalog().check_plan(&plan).unwrap_err();
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("zone 4"), "{problems:?}");
    }

    #[test]
    fn chinese_text_gets_the_smaller_chinese_room() {
        // Box 4 takes 30 Latin characters but only 15 Chinese ones.
        let latin = json!({"slides": [{"source": 1, "texts": {"4": "a".repeat(30), "7": "b"}}]});
        assert!(catalog().check_plan(&latin).is_ok());
        let chinese = json!({"slides": [{"source": 1, "texts": {"4": "字".repeat(30), "7": "b"}}]});
        let problems = catalog().check_plan(&chinese).unwrap_err();
        assert!(problems[0].contains("zone 4") && problems[0].contains("15"), "{problems:?}");
    }

    #[test]
    fn the_lenient_check_accepts_a_long_text_but_still_wants_every_box() {
        let long = json!({"slides": [{"source": 1, "texts": {"4": "x".repeat(500), "7": "y"}}]});
        assert!(catalog().check_plan(&long).is_err());
        assert!(catalog().check_plan_lenient(&long).is_ok());
        let missing = json!({"slides": [{"source": 1, "texts": {"4": "x"}}]});
        assert!(catalog().check_plan_lenient(&missing).is_err());
    }

    #[test]
    fn the_views_leave_out_the_hidden_boxes() {
        let views = catalog().views();
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].slots.iter().map(|s| s.id).collect::<Vec<_>>(), [4, 7]);
    }

    #[test]
    fn wrong_shapes_are_refused() {
        assert!(catalog().check_plan(&json!({})).is_err());
        assert!(catalog().check_plan(&json!({"slides": []})).is_err());
        assert!(catalog().check_plan(&json!({"slides": [{"source": 2, "texts": {"3": 5}}]})).is_err());
        assert!(catalog().check_plan(&json!({"slides": [{"source": 2, "texts": ["x"]}]})).is_err());
    }

    #[test]
    fn the_description_lists_the_visible_boxes_only() {
        let text = catalog().describe();
        assert!(text.contains("Page 1 (1 image)") && text.contains("zone 4") && text.contains("Page 2 (sans image)"));
        assert!(!text.contains("zone 9"));
    }

    #[test]
    fn the_description_gives_the_page_names_and_the_empty_photo_places() {
        let mut catalog = catalog();
        catalog.slides[0].name = "Deux portraits".to_string();

        let text = catalog.describe();

        assert!(text.contains("Page 1 « Deux portraits » (1 image)"), "{text}");
        assert!(text.contains("place de photo « Photo » (ronde)"), "{text}");
        assert!(text.contains("Page 2 (sans image)"), "{text}");
    }

    #[test]
    fn the_pages_left_with_an_empty_photo_place_are_found() {
        let plan = json!({"slides": [{"source": 2, "texts": {}}, {"source": 1, "texts": {}}, {"source": 1, "texts": {}, "pictures": {"12": "/p.jpg"}}]});

        assert_eq!(catalog().pages_with_empty_photos(&plan), vec![2]);
        assert!(catalog().pages_with_empty_photos(&json!({})).is_empty());
    }

    #[test]
    fn a_catalog_without_pages_is_refused() {
        assert!(Catalog::parse(r#"{"slides": []}"#).is_err());
        assert!(Catalog::parse("pas du json").is_err());
    }
}
