import { describe, expect, test } from "vitest"

import type { ProcessResult, ReportRow } from "@/lib/jour-abs"

import { buildEmployeeRows, contractLabel, filterEmployees } from "./employee-summary"

const utc = (m: number, d: number) => Date.UTC(2026, m - 1, d)

const row = (name: string, extra: Partial<ReportRow> = {}): ReportRow => ({
  name, systemDays: 20, ruleDays: 20, contract: "CDI", contractHours: 39,
  jourAbs: 2, joursEnPlus: 0.5, net: 1.5, reason: "ok", ...extra,
})

function result(over: Partial<ProcessResult> = {}): ProcessResult {
  return {
    period: { first: utc(10, 1), last: utc(10, 31) },
    employees: 3,
    report: [row("Paul MARTIN"), row("Lea BERNARD", { systemDays: 22, ruleDays: 20.5 }), row("Zoé DURAND")],
    primes: [
      { name: "Paul MARTIN", prime: 350 },
      { name: "Lea BERNARD", prime: 100 },
      { name: "Zoé DURAND", prime: 300 },
    ],
    longDays: [
      { name: "Paul MARTIN", date: utc(10, 5), hours: 9.5, exportHours: 9.5, overlap: false },
      { name: "Paul MARTIN", date: utc(10, 26), hours: 11, exportHours: 14, overlap: true },
    ],
    duplicateShifts: [
      { name: "Paul MARTIN", date: utc(10, 26), poste: "EF+Riz", start: "18h00", end: "23h15", hours: 5.25, dayHours: 8.75, exportHours: 14 },
    ],
    ...over,
  }
}

describe("contractLabel", () => {
  test.each([
    [{ contract: "CDI", contractHours: 39 }, "CDI 39 h"],
    [{ contract: "CDD", contractHours: 24.5 }, "CDD 24,5 h"],
    [{ contract: "Extra", contractHours: 39 }, "Extra"],
    [{ contract: "Aucun contrat", contractHours: null }, "Aucun contrat"],
    [{ contract: "CDI", contractHours: null }, "CDI"],
  ])("%j -> %s", (r, label) => {
    expect(contractLabel(r)).toBe(label)
  })
})

describe("buildEmployeeRows", () => {
  const previous = [
    { name: "Paul MARTIN", prime: 250 },
    { name: "lea bernard", prime: 100 },
  ]

  test("merges every check into one row per employee", () => {
    const [paul] = buildEmployeeRows(result(), previous)

    expect(paul).toMatchObject({
      name: "Paul MARTIN", contract: "CDI 39 h", jourAbs: 2, joursEnPlus: 0.5, net: 1.5,
      longDays: 2, maxHours: 11, duplicates: 1, prime: 350,
      primeChange: { previous: 250, delta: 100 },
    })
  })

  test("flags what needs a look: duplicates, long days and primes up", () => {
    const rows = buildEmployeeRows(result(), previous)

    expect(rows.map((r) => [r.name, r.flags])).toEqual([
      ["Paul MARTIN", ["duplicate", "long", "primeUp"]],
      ["Lea BERNARD", ["gap"]],
      ["Zoé DURAND", ["primeUp"]],
    ])
  })

  test("matches last month's prime ignoring case and accents; absent counts as no previous", () => {
    const rows = buildEmployeeRows(result(), previous)

    expect(rows[1].primeChange).toEqual({ previous: 100, delta: 0 })
    expect(rows[2].primeChange).toEqual({ previous: null, delta: 300 })
  })

  test("without a previous month there is no prime comparison", () => {
    const rows = buildEmployeeRows(result(), null)

    expect(rows.every((r) => r.primeChange === null)).toBe(true)
    expect(rows.flatMap((r) => r.flags)).not.toContain("primeUp")
  })

  test("an unreadable prime is left out of the comparison", () => {
    const rows = buildEmployeeRows(result({ primes: [{ name: "Paul MARTIN", prime: null }] }), previous)

    expect(rows[0]).toMatchObject({ prime: null, primeChange: null })
    expect(rows[0].flags).not.toContain("primeUp")
  })

  test("an employee without any long day has no longest day", () => {
    const [, lea] = buildEmployeeRows(result(), previous)

    expect(lea).toMatchObject({ longDays: 0, maxHours: null, duplicates: 0 })
  })
})

describe("filterEmployees", () => {
  const rows = buildEmployeeRows(result(), [{ name: "Paul MARTIN", prime: 250 }])

  test("searches names ignoring case and accents", () => {
    expect(filterEmployees(rows, "zoe", false).map((r) => r.name)).toEqual(["Zoé DURAND"])
    expect(filterEmployees(rows, "  MART ", false).map((r) => r.name)).toEqual(["Paul MARTIN"])
  })

  test("keeps only rows to check when asked (a worked-day gap alone is not one)", () => {
    expect(filterEmployees(rows, "", true).map((r) => r.name)).toEqual(["Paul MARTIN", "Zoé DURAND"])
  })

  test("returns everyone without a query and without the filter", () => {
    expect(filterEmployees(rows, "", false)).toHaveLength(3)
  })
})
