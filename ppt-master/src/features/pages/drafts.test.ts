import { describe, expect, test } from "vitest"

import type { TemplatePage, TemplateSlot } from "@/lib/types"

import { copyOf, drawnParagraphs, emptyDraft, isTooLong, moved, photoLabel, restore, roomFor, snippetOf, startingDeck, toInputs, withInputs } from "./drafts"

const slot = (id: number, capacity = 20, paragraphs = 1): TemplateSlot => ({
  id,
  name: "",
  sample: [],
  paragraphs,
  capacity,
  capacityCjk: capacity / 2,
})

const pages: TemplatePage[] = [
  { index: 1, name: "Couverture", pictures: 0, layout: null, slots: [slot(4, 20), slot(7, 40, 2)] },
  { index: 2, name: "Liste de points", pictures: 0, layout: null, slots: [slot(3)] },
  { index: 3, name: "Fin", pictures: 0, layout: null, slots: [slot(2)] },
]

describe("startingDeck", () => {
  test("starts with a cover, a list and an ending when the template has them", () => {
    expect(startingDeck(pages).map((d) => d.source)).toEqual([1, 2, 3])
    expect(startingDeck([pages[1]]).map((d) => d.source)).toEqual([2])
    expect(startingDeck([{ ...pages[0], name: "" }])).toEqual([])
  })
})

describe("toInputs", () => {
  test("splits a box into paragraphs and keeps an empty box as one empty text", () => {
    const draft = { ...emptyDraft(pages[0]), texts: { "4": "  Titre ", "7": "Un\n\n  Deux\n" } }

    expect(toInputs([draft])).toEqual([{ source: 1, texts: { "4": ["Titre"], "7": ["Un", "Deux"] }, pictures: {} }])
    expect(toInputs([emptyDraft(pages[0])])[0].texts).toEqual({ "4": [""], "7": [""] })
  })
})

describe("pictures", () => {
  const picture = { path: "/Images/portrait.jpg", name: "portrait.jpg", thumbnail: "data:image/jpeg;base64,AAAA" }

  test("only the file of each chosen picture is sent to build the deck", () => {
    const draft = { ...emptyDraft(pages[0]), pictures: { "12": picture } }

    expect(toInputs([draft])[0].pictures).toEqual({ "12": "/Images/portrait.jpg" })
  })

  test("a copy of a page has its own pictures, so changing one leaves the other", () => {
    const draft = { ...emptyDraft(pages[0]), pictures: { "12": picture } }
    const copy = copyOf(draft)

    copy.pictures["13"] = picture

    expect(Object.keys(draft.pictures)).toEqual(["12"])
    expect(copy.key).not.toBe(draft.key)
  })

  test("a restored deck starts without pictures: the files are asked for again", () => {
    expect(restore([{ source: 1, texts: {}, pictures: { "12": picture } }], pages)[0].pictures).toEqual({})
  })

  test("improving the wording keeps the pictures", () => {
    const draft = { ...emptyDraft(pages[0]), pictures: { "12": picture } }

    expect(withInputs([draft], [{ source: 1, texts: { "4": ["Mieux"] }, pictures: {} }])[0].pictures).toEqual({ "12": picture })
  })

  test("a photo place is named without the advice in brackets", () => {
    expect(photoLabel({ id: 8, name: "Photo ronde (clic droit, Format de la forme)", round: true, ratio: 1 }, 0)).toBe("Photo ronde")
    expect(photoLabel({ id: 8, name: "", round: true, ratio: 1 }, 1)).toBe("Photo 2")
  })
})

describe("withInputs", () => {
  test("puts improved texts into the same pages and leaves others alone", () => {
    const drafts = [{ ...emptyDraft(pages[0]), texts: { "4": "a", "7": "b" } }, emptyDraft(pages[1])]

    const improved = withInputs(drafts, [
      { source: 1, texts: { "4": ["Mieux"], "7": ["x", "y"], "99": ["inconnu"] }, pictures: {} },
      { source: 3, texts: { "3": ["ignoré"] }, pictures: {} },
    ])

    expect(improved[0].texts).toEqual({ "4": "Mieux", "7": "x\ny" })
    expect(improved[1]).toBe(drafts[1])
  })
})

describe("room and length", () => {
  test("a box takes fewer Chinese characters than Latin ones", () => {
    expect(roomFor(slot(1, 20), "abc")).toBe(20)
    expect(roomFor(slot(1, 20), "你好世界")).toBe(10)
    expect(isTooLong(slot(1, 20), "a".repeat(21))).toBe(true)
    expect(isTooLong(slot(1, 20), "字".repeat(11))).toBe(true)
    expect(isTooLong(slot(1, 20), "字".repeat(10))).toBe(false)
  })

  test("line breaks do not count", () => {
    expect(isTooLong(slot(1, 4), "ab\ncd")).toBe(false)
  })
})

describe("restore", () => {
  test("keeps what the template still has and drops the rest", () => {
    const saved = [
      { source: 1, texts: { "4": "Titre", "7": "Corps", "50": "reste" } },
      { source: 9, texts: {} },
      { source: 2 },
      "n'importe quoi",
    ]

    const drafts = restore(saved, pages)

    expect(drafts).toHaveLength(1)
    expect(drafts[0].texts).toEqual({ "4": "Titre", "7": "Corps" })
    expect(restore("pas une liste", pages)).toEqual([])
  })
})

describe("list helpers", () => {
  test("moved swaps neighbours and stops at the ends", () => {
    expect(moved([1, 2, 3], 1, -1)).toEqual([2, 1, 3])
    expect(moved([1, 2, 3], 1, 1)).toEqual([1, 3, 2])
    expect(moved([1, 2, 3], 0, -1)).toEqual([1, 2, 3])
    expect(moved([1, 2, 3], 2, 1)).toEqual([1, 2, 3])
  })

  test("a copy has its own key and its own texts", () => {
    const draft = { ...emptyDraft(pages[0]), texts: { "4": "a", "7": "" } }
    const copy = copyOf(draft)

    expect(copy.key).not.toBe(draft.key)
    expect(copy.texts).toEqual(draft.texts)
    expect(copy.texts).not.toBe(draft.texts)
  })

  test("snippetOf is the first line typed", () => {
    expect(snippetOf({ ...emptyDraft(pages[0]), texts: { "4": "", "7": "\nPremier\nSecond" } }, pages[0])).toBe("Premier")
    expect(snippetOf(emptyDraft(pages[0]), pages[0])).toBe("")
  })
})

describe("drawnParagraphs", () => {
  const look = { size: 2, bold: false, color: null, align: "left" as const, bullet: false, gap: 0 }
  const shape = {
    id: 4,
    kind: "text" as const,
    x: 0,
    y: 0,
    w: 1,
    h: 1,
    fill: null,
    round: false,
    paragraphs: [
      { ...look, text: "Exemple un", bold: true },
      { ...look, text: "" },
      { ...look, text: "Exemple deux" },
    ],
  }

  test("shows the example faintly while nothing is typed", () => {
    const drawn = drawnParagraphs(shape, "  \n")

    expect(drawn.map((p) => p.text)).toEqual(["Exemple un", "Exemple deux"])
    expect(drawn.every((p) => p.placeholder)).toBe(true)
  })

  test("gives each typed line the look of the paragraph in its position, the last one's after that", () => {
    const drawn = drawnParagraphs(shape, "A\nB\nC")

    expect(drawn.map((p) => [p.text, p.bold, p.placeholder])).toEqual([
      ["A", true, false],
      ["B", false, false],
      ["C", false, false],
    ])
  })

  test("a shape without text draws nothing", () => {
    expect(drawnParagraphs({ ...shape, paragraphs: undefined }, "x")).toEqual([])
  })
})
