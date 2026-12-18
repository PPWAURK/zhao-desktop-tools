// The commands of the Rust side (src-tauri/src/commands.rs) behind one small interface.
import { invoke, isTauri } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"

import { createMockBackend } from "./mock-backend"
import type {
  DeckLimits,
  JobEvent,
  KeyStatus,
  ModelChoice,
  PageInput,
  PickedFile,
  PickedPicture,
  PolishResult,
  Status,
  TemplateInfo,
  TemplatePage,
} from "./types"

export type Backend = {
  status(): Promise<Status>
  install(): Promise<void>
  /** Resolves with the path of the finished deck. */
  generateSample(): Promise<string>
  cancel(): Promise<boolean>
  reveal(path: string): Promise<void>
  openProjectPage(): Promise<void>
  openConsolePage(): Promise<void>
  keyStatus(): Promise<KeyStatus>
  /** Checks the key with Anthropic and saves it only if it works. */
  saveApiKey(key: string): Promise<KeyStatus>
  deleteApiKey(): Promise<KeyStatus>
  deckLimits(): Promise<DeckLimits>
  pickSourceFiles(): Promise<PickedFile[]>
  /** Resolves with the paths of the finished decks (one, or one per document when asked). */
  generateDeck(brief: string, files: string[], model: ModelChoice): Promise<string[]>
  templateStatus(): Promise<TemplateInfo | null>
  /** Asks for a .pptx and keeps it as the template; null when the user closes the picker. */
  pickTemplate(): Promise<TemplateInfo | null>
  /** Keeps the template that ships with the app. */
  useDefaultTemplate(): Promise<TemplateInfo>
  removeTemplate(): Promise<void>
  /** Fills the template; resolves with the path of the saved deck. */
  fillTemplate(brief: string, files: string[], model: ModelChoice, polish: boolean): Promise<string[]>
  /** The pages of the template in use (the one that ships with the app when none was chosen). */
  templatePages(): Promise<TemplatePage[]>
  /** Asks for a picture (PNG, JPG, WebP) for a photo place; null when the user closes the picker. */
  pickPicture(): Promise<PickedPicture | null>
  /** Builds a deck from pages typed by hand, without any AI; resolves with its path. */
  buildPages(title: string, pages: PageInput[]): Promise<string>
  /** Asks Claude to improve the wording of the typed pages. */
  polishPages(pages: PageInput[]): Promise<PolishResult>
  openDeck(path: string): Promise<void>
  onEvent(handler: (event: JobEvent) => void): Promise<UnlistenFn>
}

const tauriBackend: Backend = {
  status: () => invoke<Status>("component_status"),
  install: () => invoke<void>("install_component"),
  generateSample: () => invoke<string>("generate_sample"),
  cancel: () => invoke<boolean>("cancel_job"),
  reveal: (path) => invoke<void>("reveal_path", { path }),
  openProjectPage: () => invoke<void>("open_project_page"),
  openConsolePage: () => invoke<void>("open_console_page"),
  keyStatus: () => invoke<KeyStatus>("key_status"),
  saveApiKey: (key) => invoke<KeyStatus>("save_api_key", { key }),
  deleteApiKey: () => invoke<KeyStatus>("delete_api_key"),
  deckLimits: () => invoke<DeckLimits>("deck_limits"),
  pickSourceFiles: () => invoke<PickedFile[]>("pick_source_files"),
  generateDeck: (brief, files, model) => invoke<string[]>("generate_deck", { brief, files, model }),
  templateStatus: () => invoke<TemplateInfo | null>("template_status"),
  pickTemplate: () => invoke<TemplateInfo | null>("pick_template"),
  useDefaultTemplate: () => invoke<TemplateInfo>("use_default_template"),
  removeTemplate: () => invoke<void>("remove_template"),
  fillTemplate: (brief, files, model, polish) => invoke<string[]>("fill_template", { brief, files, model, polish }),
  templatePages: async () => {
    // The pictures of the pages are sent once for all the pages; each layout points at the same copy.
    const { pages, images } = await invoke<{ pages: TemplatePage[]; images: Record<string, string> | null }>("template_pages")
    return pages.map((page) => (page.layout ? { ...page, layout: { ...page.layout, images: images ?? {} } } : page))
  },
  pickPicture: () => invoke<PickedPicture | null>("pick_picture"),
  buildPages: (title, pages) => invoke<string>("build_pages", { title, pages }),
  polishPages: (pages) => invoke<PolishResult>("polish_pages", { pages }),
  openDeck: (path) => invoke<void>("open_deck", { path }),
  onEvent: (handler) => listen<JobEvent>("job-event", (e) => handler(e.payload)),
}

/** In the desktop app: the real commands. In `pnpm dev` in a browser: a simulation. */
export function getBackend(): Backend {
  if (!isTauri() && import.meta.env.DEV) return createMockBackend()
  return tauriBackend
}
