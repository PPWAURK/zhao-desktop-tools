import { describe, expect, test } from "vitest"

import { checkFileNames, pickMonths } from "./months"

const month = (y: number, m: number) => ({
  period: { first: Date.UTC(y, m - 1, 1), last: Date.UTC(y, m, 0) },
})

describe("checkFileNames", () => {
  test("accepts one or two .xlsx files", () => {
    expect(checkFileNames(["oct.xlsx"])).toBeNull()
    expect(checkFileNames(["oct.XLSX", "sep.xlsx"])).toBeNull()
  })

  test("rejects no file, too many files and other formats", () => {
    expect(checkFileNames([])).toMatch(/xlsx/)
    expect(checkFileNames(["a.xlsx", "b.xlsx", "c.xlsx"])).toMatch(/deux fichiers/)
    expect(checkFileNames(["oct.xls"])).toMatch(/oct\.xls/)
  })
})

// Some exports cover whole weeks: 28/09 to 01/11 is October.
const weekAlignedOctober = { period: { first: Date.UTC(2026, 8, 28), last: Date.UTC(2026, 10, 1) } }

describe("pickMonths with week-aligned exports", () => {
  test("October (28/09-01/11) is the previous month of November, in any drop order", () => {
    const nov = month(2026, 11)

    expect(pickMonths([nov, weekAlignedOctober])).toEqual({ current: nov, previous: weekAlignedOctober })
    expect(pickMonths([weekAlignedOctober, nov])).toEqual({ current: nov, previous: weekAlignedOctober })
  })

  test("two exports of the same month with different ranges are refused", () => {
    expect(pickMonths([weekAlignedOctober, month(2026, 10)])).toEqual({
      error: "Les deux fichiers couvrent le même mois : déposez le mois à traiter et le mois précédent.",
    })
  })
})

describe("pickMonths", () => {
  test("one file is the month to process, with no previous month", () => {
    const oct = month(2026, 10)
    expect(pickMonths([oct])).toEqual({ current: oct, previous: null })
  })

  test("two files: the later one is processed whatever the drop order", () => {
    const sep = month(2026, 9)
    const oct = month(2026, 10)
    expect(pickMonths([oct, sep])).toEqual({ current: oct, previous: sep })
    expect(pickMonths([sep, oct])).toEqual({ current: oct, previous: sep })
  })

  test("two files of the same month are refused", () => {
    expect(pickMonths([month(2026, 10), month(2026, 10)])).toEqual({
      error: "Les deux fichiers couvrent le même mois : déposez le mois à traiter et le mois précédent.",
    })
  })
})
