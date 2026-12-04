import { describe, expect, test } from "vitest"

import { intensity, monthDays, placeByDay } from "./month-grid"

const utc = (y: number, m: number, d: number) => Date.UTC(y, m - 1, d)
const october = { first: utc(2026, 10, 1), last: utc(2026, 10, 31) }

describe("monthDays", () => {
  test("lists every day of the month with its weekday", () => {
    const days = monthDays(october)

    expect(days).toHaveLength(31)
    expect(days[0]).toMatchObject({ day: 1, weekday: 4, isWeekend: false }) // Thursday
    expect(days[30]).toMatchObject({ day: 31, weekday: 6, isWeekend: true }) // Saturday
  })

  test("marks Saturdays and Sundays as the weekend", () => {
    const weekend = monthDays(october).filter((d) => d.isWeekend).map((d) => d.day)

    expect(weekend).toEqual([3, 4, 10, 11, 17, 18, 24, 25, 31])
  })

  test("handles a short month", () => {
    expect(monthDays({ first: utc(2027, 2, 1), last: utc(2027, 2, 28) })).toHaveLength(28)
  })
})

describe("intensity", () => {
  test.each([
    [9, 1],
    [9.99, 1],
    [10, 2],
    [10.99, 2],
    [11, 3],
    [14, 3],
  ])("%s h is level %s", (hours, level) => {
    expect(intensity(hours)).toBe(level)
  })
})

describe("placeByDay", () => {
  test("keys the long days by day of the month", () => {
    const a = { name: "Paul MARTIN", date: utc(2026, 10, 12), hours: 9.5, exportHours: 9.5, overlap: false }
    const b = { name: "Paul MARTIN", date: utc(2026, 10, 26), hours: 11, exportHours: 14, overlap: true }

    const byDay = placeByDay([a, b])

    expect(byDay.get(12)).toBe(a)
    expect(byDay.get(26)).toBe(b)
    expect(byDay.get(13)).toBeUndefined()
  })
})
