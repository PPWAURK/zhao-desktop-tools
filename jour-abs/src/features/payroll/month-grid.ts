import type { LongDay, Period } from "@/lib/jour-abs"

const DAY_MS = 86_400_000
const SATURDAY = 6
const SUNDAY = 0

export type GridDay = { day: number; weekday: number; isWeekend: boolean }

/** Every day of the period (dates from the core are UTC midnights). */
export function monthDays(period: Period): GridDay[] {
  const count = Math.round((period.last - period.first) / DAY_MS) + 1
  return Array.from({ length: count }, (_, i) => {
    const date = new Date(period.first + i * DAY_MS)
    const weekday = date.getUTCDay()
    return { day: date.getUTCDate(), weekday, isWeekend: weekday === SATURDAY || weekday === SUNDAY }
  })
}

export type Level = 1 | 2 | 3

/** Darker for longer days: 9–10 h, 10–11 h, 11 h or more. */
export function intensity(hours: number): Level {
  if (hours >= 11) return 3
  if (hours >= 10) return 2
  return 1
}

/** The long days of one employee, keyed by day of the month. */
export function placeByDay(days: LongDay[]): Map<number, LongDay> {
  return new Map(days.map((d) => [new Date(d.date).getUTCDate(), d]))
}
