import { JourAbs, type NoAbsReason, type PrimeEntry, type ProcessResult, type ReportRow } from "@/lib/jour-abs"

import { formatNumber } from "./format"

/** What deserves a look; a worked-day gap is shown but is only informative. */
export type Flag = "duplicate" | "long" | "primeUp" | "gap"
const ISSUE_FLAGS: Flag[] = ["duplicate", "long", "primeUp"]

export type PrimeChange = { previous: number | null; delta: number }

export type EmployeeRow = {
  name: string
  contract: string
  ruleDays: number
  systemDays: number | null
  jourAbs: number | null
  joursEnPlus: number | null
  net: number | null
  reason: NoAbsReason
  longDays: number
  maxHours: number | null
  duplicates: number
  prime: number | null
  /** Null without a previous month or when a prime cannot be read. */
  primeChange: PrimeChange | null
  flags: Flag[]
}

/** "CDI 39 h", "Extra", "Aucun contrat". */
export function contractLabel(r: Pick<ReportRow, "contract" | "contractHours">): string {
  if (r.contract === "Extra" || r.contract === "Aucun contrat" || r.contractHours === null) return r.contract
  return `${r.contract} ${formatNumber(r.contractHours)} h`
}

const groupBy = <T extends { name: string }>(items: T[]) =>
  items.reduce((map, item) => map.set(item.name, [...(map.get(item.name) ?? []), item]), new Map<string, T[]>())

function previousPrimeByName(previous: PrimeEntry[] | null) {
  return new Map((previous ?? []).map((p) => [JourAbs.normalizeName(p.name), p.prime]))
}

/** One row per employee, joining the JOUR ABS result with every check. */
export function buildEmployeeRows(result: ProcessResult, previous: PrimeEntry[] | null): EmployeeRow[] {
  const longByName = groupBy(result.longDays)
  const duplicatesByName = groupBy(result.duplicateShifts)
  const primeByName = new Map(result.primes.map((p) => [p.name, p.prime]))
  const lastMonth = previousPrimeByName(previous)
  const primeUp = new Set(previous ? JourAbs.primeIncreases(result.primes, previous).map((r) => r.name) : [])

  return result.report.map((r) => {
    const long = longByName.get(r.name) ?? []
    const duplicates = duplicatesByName.get(r.name)?.length ?? 0
    const prime = primeByName.get(r.name) ?? null
    const key = JourAbs.normalizeName(r.name)
    const before = lastMonth.has(key) ? lastMonth.get(key) : null
    const comparable = previous !== null && prime !== null && before !== undefined
    const flags: Flag[] = [
      ...(duplicates > 0 ? (["duplicate"] as const) : []),
      ...(long.length > 0 ? (["long"] as const) : []),
      ...(primeUp.has(r.name) ? (["primeUp"] as const) : []),
      ...(r.systemDays !== r.ruleDays ? (["gap"] as const) : []),
    ]
    return {
      name: r.name,
      contract: contractLabel(r),
      ruleDays: r.ruleDays,
      systemDays: r.systemDays,
      jourAbs: r.jourAbs,
      joursEnPlus: r.joursEnPlus,
      net: r.net,
      reason: r.reason,
      longDays: long.length,
      maxHours: long.length ? Math.max(...long.map((d) => d.hours)) : null,
      duplicates,
      prime,
      primeChange: comparable ? { previous: before, delta: prime - (before ?? 0) } : null,
      flags,
    }
  })
}

/** Searches names (ignoring case and accents); optionally keeps only rows worth checking. */
export function filterEmployees(rows: EmployeeRow[], query: string, onlyIssues: boolean): EmployeeRow[] {
  const needle = JourAbs.normalizeName(query)
  return rows.filter(
    (r) =>
      (!needle || JourAbs.normalizeName(r.name).includes(needle)) &&
      (!onlyIssues || r.flags.some((f) => ISSUE_FLAGS.includes(f)))
  )
}
