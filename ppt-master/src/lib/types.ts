// Shapes of what the Rust side sends (camelCase, see src-tauri/src/events.rs and installer.rs).

export type EventKind = "stage" | "progress" | "log" | "stageDone" | "done" | "failed" | "usage"

export type JobName = "install" | "sample" | "deck"

export type JobEvent = {
  job: JobName
  kind: EventKind
  stage: string
  message: string
  percent: number | null
}

export type Status = {
  ready: boolean
  supported: boolean
  skillVersion: string
  sizeBytes: number
  root: string
}

/** What the window may know about the API key: never the key itself. */
export type KeyStatus = {
  saved: boolean
  /** The last characters, such as "…ab12". */
  hint: string | null
}

export type DeckLimits = {
  maxCostUsd: number
  maxFillCostUsd: number
  maxBriefChars: number
  maxFiles: number
}

export type PickedFile = {
  path: string
  name: string
}

export type ModelChoice = "opus" | "sonnet"

/** One box of a template page, as someone filling it in sees it. */
export type TemplateSlot = {
  id: number
  /** The name the template gives the box; empty when it has none. */
  name: string
  sample: string[]
  paragraphs: number
  /** About how many Latin characters fit, and how many Chinese/Japanese/Korean ones. */
  capacity: number
  capacityCjk: number
}

/** One paragraph of a box as drawn: sizes are a share of the page width (1 = 1 % of it), so they scale with the preview. */
export type PreviewParagraph = {
  text: string
  size: number
  bold: boolean
  color: string | null
  align: "left" | "center" | "right"
  bullet: boolean
  gap: number
}

/** A shape of a template page: a position and size as shares of the page, a fill, and for boxes their text. */
/** A colour gradient: the angle OOXML gives (0 = left to right, 90 = top to bottom) and the stops from 0 to 1. */
export type PreviewGradient = { angle: number; stops: { pos: number; color: string }[] }

export type PreviewShape = {
  id: number
  kind: "shape" | "text" | "picture"
  x: number
  y: number
  w: number
  h: number
  fill: string | null
  gradient?: PreviewGradient | null
  round: boolean
  anchor?: "top" | "middle" | "bottom"
  /** A picture: the key of its small copy in the page's `images`, and how opaque it is (1 = fully). */
  image?: string | null
  opacity?: number
  paragraphs?: PreviewParagraph[]
}

export type PageLayout = {
  /** Height over width of the page. */
  ratio: number
  background: string | null
  gradient?: PreviewGradient | null
  /** The typefaces of the template's theme, in order of preference. */
  fonts?: string[]
  shapes: PreviewShape[]
  /** Small copies of the page's pictures as data URIs, by key. */
  images?: Record<string, string>
}

/** A place on a page for a picture the person chooses; the picture is cut to its shape. */
export type PagePhoto = {
  id: number
  name: string
  round: boolean
  /** Width over height. */
  ratio: number
}

/** A picture chosen for a photo place: its file, and a small copy to show in the window. */
export type PickedPicture = { path: string; name: string; thumbnail: string }

export type TemplatePage = {
  index: number
  name: string
  pictures: number
  slots: TemplateSlot[]
  /** Absent for a template read before photo places existed. */
  photos?: PagePhoto[]
  /** Null for a template read before previews existed. */
  layout: PageLayout | null
}

/** A page of the deck being filled: the template page it copies, and the text of each box (one item per paragraph). */
export type PageInput = {
  source: number
  texts: Record<string, string[]>
  /** Photo place id (as text) → the picture file chosen for it. */
  pictures: Record<string, string>
}

export type PolishResult = { pages: PageInput[]; usage: string }

/** "template": fill the user's template (quick, cheap). "free": Claude designs every page. */
export type DeckMode = "template" | "free"

export type TemplateInfo = {
  name: string
  pages: number
  /** Text boxes Claude can fill, over all pages. */
  textBoxes: number
}
