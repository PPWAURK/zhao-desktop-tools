# PPT Master (desktop app)

A desktop app (Tauri 2, Windows + macOS) around the open-source
[PPT Master](https://github.com/hugohe3/ppt-master) skill by Hugo He (MIT license): it turns
documents or topics into native, editable PowerPoint decks.

**Status: preview.** The app installs everything PPT Master needs, in its own private folder,
builds an official sample deck to prove it works, and builds a deck from a brief with Claude
(the user's own Anthropic API key). The Claude path is covered by tests against a stand-in API;
a full run against the real API has not been done yet.

## How it works

PPT Master is a *workflow for an AI agent* plus Python scripts. This app provides the Python side:

| Step | What happens | Where |
| --- | --- | --- |
| 1 | Download [uv](https://github.com/astral-sh/uv) (pinned version, SHA-256 checked) | `<app data>/uv` |
| 2 | Download the official PPT Master release zip (pinned version, SHA-256 checked) and unpack only `skills/ppt-master` | `<app data>/skill` |
| 3 | `uv venv --python 3.12`: uv downloads its own Python; the user's Python is never used | `<app data>/env`, `<app data>/py` |
| 4 | `uv pip install -r skill/requirements.txt` | `<app data>/env` |
| 5 | Run the skill's own `attribution_guard.py` integrity check | |

Each finished step is recorded in `installed.json`, so an interrupted installation resumes. A new
skill version rebuilds the environment. About 450 MB on disk once installed. Nothing outside the
app's data folder is touched.

"Create a sample deck" copies the bundled example project, then runs the skill's
`finalize_svg.py`, `svg_quality_checker.py` and `svg_to_pptx.py`, and saves the `.pptx` in
`Documents/PPT Master`.

## Layout

```
src/                      React + Tailwind + shadcn/ui (French UI)
  features/job            progress state (pure reducer, tested), step list, log panel
  features/setup|sample   the two cards
  lib/backend.ts          the Tauri commands; lib/mock-backend.ts is a browser-only simulation
src-tauri/src
  manifest.rs             pinned versions, URLs, checksums  (change these to upgrade)
  layout.rs               folders + installed.json marker
  download.rs archive.rs  verified download; safe unpacking (zip-slip tested)
  runner.rs               run a program, stream its lines, cancel it
  installer.rs sample.rs  the two jobs
  commands.rs             what the window can call
src-tauri/tests/smoke.rs  real end-to-end run (internet): cargo test -- --ignored
src-tauri/resources/sample-project   official example (MIT, see its NOTICE.md)
```

## Develop

```bash
pnpm install
pnpm dev             # UI in a browser with a simulated backend (port 1430)
pnpm app:dev         # the real app
pnpm test            # UI logic tests
cd src-tauri
cargo test                       # unit tests (offline)
cargo test -- --ignored          # + the real install and sample deck (downloads ~450 MB)
```

## Building a deck with Claude

The user enters an Anthropic API key (checked online, then kept in the system keychain; the window
only ever sees its last four characters), writes a brief, optionally picks documents, and chooses
Opus or Sonnet. The app then runs PPT Master's *Quick Generate* profile with Claude as the agent:

- Each deck gets a working folder, `Documents/PPT Master/Projets/<title>`, with the user's
  documents copied into `sources/`. The finished `.pptx` is copied to `Documents/PPT Master`.
- Claude has four tools and no shell: `read_file`, `write_file`, `list_dir`, `run_script`.
  It reads the working folder and the installed skill, and writes only in the working folder
  (`src-tauri/src/agent/sandbox.rs`).
- `run_script` runs only the scripts listed in `ALLOWED_SCRIPTS` (`agent/tools.rs`): the local
  ones a deck is built from. Image generation, web search, audio, the browser-based editors and
  the updater are not on the list. Every argument must stay inside the working folder; web
  addresses are refused. Scripts start without the user's environment variables and with a
  dead proxy, so a document cannot make a converter fetch something from the internet.
  This is a check on arguments and names, not an operating-system sandbox.
- The run stops at an estimated $10, after 90 minutes, after 300 steps, or when the user cancels.
  The cost is an estimate from the token counts at list prices.
- Only a `.pptx` that the exporter wrote into a project's `exports/` folder during the run is
  delivered, and not if it would load files from another computer when opened.

When upgrading the skill, re-read `ALLOWED_SCRIPTS`: a script that gains network access or a new
kind of argument needs a fresh look.

## Filling a template

The cheap way to make a deck. The user keeps one finished `.pptx` as the template (kept in the
app's data folder). `src-tauri/resources/template_tool.py`, which ships with the app and runs in
PPT Master's Python, reads it (`catalog`: for every page, its text boxes with their id, size and
example text, and its pictures) and builds from it (`build`: copies pages of the template, in any
order and as often as needed, and replaces the text of the boxes named in a plan).

- One conversation with Claude per deck (`src-tauri/src/fill/`): the documents are turned into
  text locally, then one request carries the page catalog, the brief and the text. Claude hands in
  a plan with a single tool, `submit_deck`. The plan is checked against the catalog (unknown page
  or box, a box left unfilled, a text far longer than its box) and sent back with the problems, at
  most twice. A few cents with Sonnet, capped at $2.
- Pictures, shapes, colours, fonts, transitions and animations are copied untouched; only text
  changes. Boxes placed off the page (used by transitions) and number badges are left alone. Text
  drawn as a shape (such as a large title cut out of a picture) cannot be edited.
- The working folder, which holds copies of the documents, is removed after a successful run.
- Page by page (`fill/pages.rs`, `src/features/pages/`): the colleague picks page types from
  thumbnails (each page redrawn by the preview from the template's layout),
  types the text of each box (a counter per box, in Latin or CJK room) and builds the deck with
  no AI and no key. The deck being filled is kept in the window's local storage. One optional
  request asks Claude to improve the wording of the typed pages; it must return the same pages in
  the same order, and the previous texts can be restored. The window redraws the open page live (`page-preview.tsx`) from the layout that
  `template_tool.py catalog` exports for each page (shapes, fills, text styles, as shares of the page,
  so it scales); pictures are drawn as grey tiles and text wraps approximately like PowerPoint's.
  `src/lib/mock-pages.json` is that catalog for the default template, for `pnpm dev` in a browser. Boxes are named in the template
  (`make_default_template.py` names them); a name that ends in a number is PowerPoint's own and is
  not shown.
- A brand template can be drawn from a brand folder with `scripts/make_zhao_template.py <folder> <out.pptx>`:
  35 pages (festive covers and section pages, then content layouts: lists, columns, cards, figures, steps,
  portraits, quotes, free pages...). Each content page sits on one of eight backgrounds that combine a large
  faint red or white folk-art motif with one or two faint red brush characters, so neighbouring pages differ
  and any can follow any other. All text uses the brand's brush font (江西拙楷), which must be installed on the
  computer that opens the deck. The pictures are read from the folder and embedded in the output only: none is
  kept in the repository. The window's preview and the list of page types redraw each page from the layout and
  the small pictures the catalog carries (shared by all pages).
- Photos: any shape of a template page named "Photo ..." (a pale rectangle or oval) is offered in the page editor as a
  place for a picture ("Choisir une image"). The build replaces the shape by the picture, cut from its centre to the
  shape's proportions (a circle for an oval) and shrunk to at most 1800 px. The file must come from the app's own picker
  (the window cannot hand over another path), it is read by the Python script only, and its path is never sent to
  Claude when improving the wording. Chosen pictures are not kept when the window is closed. The brand template has
  twelve pages with photo places, including portraits, two and three photos, a large photo and a full-page photo.
- A default template ships with the app (`src-tauri/resources/default_template.pptx`, eleven
  pages: cover, agenda, section, bullets, two columns, three cards, four figures, four steps, key
  message, paragraph, closing). It is drawn by `scripts/make_default_template.py`; change that
  script and run it with PPT Master's Python rather than editing the file. The catalog gives each
  box a size for Latin and for Chinese/Japanese/Korean text, since the latter is about twice as wide.

## Upgrading PPT Master

Change `SKILL_VERSION`, `SKILL_URL` and `SKILL_SHA256` in `src-tauri/src/manifest.rs`
(the release asset's SHA-256 is shown by `gh api repos/hugohe3/ppt-master/releases/latest`),
then run the smoke test.

## Not yet done

- A run against the real Anthropic API (needs a key and costs a few dollars).
- The interactive profiles of the workflow (confirmation steps, AI images, narration).
- Template mode: replacing pictures and charts, tables, and more than one template.
- A content security policy for the window, and an operating-system sandbox for the scripts.
- Cleaning old working folders in `Documents/PPT Master/Projets`.
- Optional heavy libraries on demand (PDF reading and OCR are ~190 MB of the 450 MB).
- Auto-update, release workflow (`ppt-master-v*` tags), the entry in Super Xiaona.
- Intel Mac check (PyMuPDF has no wheel for the newest version on Intel).

## Credits

PPT Master by Hugo He, MIT License. The skill is downloaded unmodified from its official release;
it verifies its own attribution files before running. uv by Astral (Apache-2.0 / MIT).
