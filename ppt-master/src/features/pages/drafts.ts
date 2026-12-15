import type { PageInput, PagePhoto, PickedPicture, PreviewParagraph, PreviewShape, TemplatePage, TemplateSlot } from "@/lib/types"

/** A page being filled in the window: the template page it copies and what is typed in each box. */
export type PageDraft = {
  key: string
  source: number
  /** Box id → the typed text, one paragraph per line. */
  texts: Record<string, string>
  /** Photo place id → the picture chosen for it. Not kept when the window is closed: the files are asked for again. */
  pictures: Record<string, PickedPicture>
}

/** Page types a new deck starts with, when the template has them. */
const STARTING_PAGES = ["Couverture", "Liste de points", "Fin"]

let counter = 0
const nextKey = () => `page-${Date.now().toString(36)}-${counter++}`

export const emptyDraft = (page: TemplatePage): PageDraft => ({
  key: nextKey(),
  source: page.index,
  texts: Object.fromEntries(page.slots.map((slot) => [String(slot.id), ""])),
  pictures: {},
})

export function startingDeck(pages: TemplatePage[]): PageDraft[] {
  return STARTING_PAGES.map((name) => pages.find((p) => p.name === name)).filter((p) => p !== undefined).map(emptyDraft)
}

export const copyOf = (draft: PageDraft): PageDraft => ({ ...draft, key: nextKey(), texts: { ...draft.texts }, pictures: { ...draft.pictures } })

/** Moves the page at `from` by `by` places; the list is returned unchanged at the ends. */
export function moved<T>(items: T[], from: number, by: number): T[] {
  const to = from + by
  if (from < 0 || from >= items.length || to < 0 || to >= items.length) return items
  const next = [...items]
  const [item] = next.splice(from, 1)
  next.splice(to, 0, item)
  return next
}

const isWide = (char: string) => /[⺀-鿿가-힯＀-￯]/.test(char)

export const lengthOf = (text: string) => [...text.replace(/\n/g, "")].length

/** How many characters the box takes for this text: Chinese, Japanese and Korean characters are wider. */
export function roomFor(slot: TemplateSlot, text: string): number {
  const chars = [...text.replace(/\n/g, "")]
  const wide = chars.filter(isWide).length
  return wide * 2 > chars.length && slot.capacityCjk > 0 ? slot.capacityCjk : slot.capacity
}

export const isTooLong = (slot: TemplateSlot, text: string) => lengthOf(text) > roomFor(slot, text)

/** What is sent to build the deck: one item per line, a box left empty as one empty text. */
export function toInputs(drafts: PageDraft[]): PageInput[] {
  return drafts.map((draft) => ({
    source: draft.source,
    texts: Object.fromEntries(
      Object.entries(draft.texts).map(([id, text]) => {
        const lines = text.split("\n").map((l) => l.trim()).filter(Boolean)
        return [id, lines.length > 0 ? lines : [""]]
      })
    ),
    pictures: Object.fromEntries(Object.entries(draft.pictures).map(([id, picture]) => [id, picture.path])),
  }))
}

/** The same pages with the texts of `inputs` (same order), for the result of improving the wording. */
export function withInputs(drafts: PageDraft[], inputs: PageInput[]): PageDraft[] {
  return drafts.map((draft, position) => {
    const input = inputs[position]
    if (!input || input.source !== draft.source) return draft
    const texts = { ...draft.texts }
    for (const [id, lines] of Object.entries(input.texts)) {
      if (id in texts) texts[id] = lines.join("\n")
    }
    return { ...draft, texts }
  })
}

/** A saved deck, kept only as far as the template still has the pages and boxes it used. */
export function restore(saved: unknown, pages: TemplatePage[]): PageDraft[] {
  if (!Array.isArray(saved)) return []
  const drafts: PageDraft[] = []
  for (const item of saved) {
    const page = pages.find((p) => p.index === item?.source)
    if (!page || typeof item.texts !== "object" || item.texts === null) continue
    const texts = Object.fromEntries(
      page.slots.map((slot) => [String(slot.id), typeof item.texts[slot.id] === "string" ? (item.texts[slot.id] as string) : ""])
    )
    drafts.push({ key: nextKey(), source: page.index, texts, pictures: {} })
  }
  return drafts
}

/** The first thing typed on a page, to recognise it in the list. */
export function snippetOf(draft: PageDraft, page: TemplatePage | undefined): string {
  for (const slot of page?.slots ?? []) {
    const first = draft.texts[String(slot.id)]?.split("\n").find((l) => l.trim())
    if (first) return first.trim()
  }
  return ""
}

export const pageLabel = (page: TemplatePage) => page.name || `Page ${page.index}`

/** What a photo place is called in the list of fields. */
export const photoLabel = (photo: PagePhoto, position: number) => photo.name.replace(/\s*\(.*\)\s*$/, "") || `Photo ${position + 1}`

export const slotLabel = (slot: TemplateSlot, position: number) => slot.name || `Zone ${position + 1}`

/** A paragraph as the preview draws it; `placeholder` marks the template's example, shown faintly when nothing is typed. */
export type DrawnParagraph = PreviewParagraph & { placeholder: boolean }

/**
 * What a box shows: the typed lines, each in the look of the template's paragraph in the same
 * position (the last one's for the extra lines), as the build does; or the example when empty.
 */
export function drawnParagraphs(shape: PreviewShape, typed: string): DrawnParagraph[] {
  const looks = (shape.paragraphs ?? []).filter((p) => p.text.trim())
  if (looks.length === 0) return []
  const lines = typed.split("\n").map((l) => l.trim()).filter(Boolean)
  if (lines.length === 0) return looks.map((p) => ({ ...p, placeholder: true }))
  return lines.map((text, position) => ({ ...looks[Math.min(position, looks.length - 1)], text, placeholder: false }))
}
