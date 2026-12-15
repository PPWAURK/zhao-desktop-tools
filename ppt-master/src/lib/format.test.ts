import { describe, expect, test } from "vitest"

import { fileNameOf, formatSize } from "./format"

describe("formatSize", () => {
  test("uses French units", () => {
    expect(formatSize(0)).toBe("0 o")
    expect(formatSize(900)).toBe("900 o")
    expect(formatSize(2048)).toBe("2 Ko")
    expect(formatSize(457 * 1024 * 1024)).toBe("457 Mo")
  })

  test("switches to gigabytes with a decimal comma", () => {
    expect(formatSize(1.5 * 1024 ** 3).replace(/\s/g, " ")).toBe("1,5 Go")
  })
})

describe("fileNameOf", () => {
  test("handles Mac and Windows paths", () => {
    expect(fileNameOf("/Users/a/Documents/PPT Master/deck.pptx")).toBe("deck.pptx")
    expect(fileNameOf("C:\\Users\\a\\Documents\\PPT Master\\deck (2).pptx")).toBe("deck (2).pptx")
    expect(fileNameOf("deck.pptx")).toBe("deck.pptx")
  })
})
