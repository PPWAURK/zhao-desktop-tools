import { useMemo, useState } from "react"
import { Search, TriangleAlert } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import type { NoAbsReason, ProcessResult } from "@/lib/jour-abs"
import { cn } from "@/lib/utils"

import { buildEmployeeRows, filterEmployees, type EmployeeRow } from "./employee-summary"
import { formatEuro, formatNumber } from "./format"
import { RuleNotes } from "./rule-notes"
import type { PreviousMonth } from "./use-payroll"
import { ViewTitle } from "./view-title"

const RULES = [
  "JOUR ABS d'une semaine = 5 − jours convertis de la semaine entière (y compris les jours du mois voisin). Une semaine compte pour le mois qui en a 4 jours ou plus.",
  "Jours convertis : 5 h ou plus dans la journée = 1 jour ; plus de 2 h et moins de 5 h = 0,5 jour ; 2 h ou moins = 0.",
  "CDI ou CDD de 35 h ou plus : une semaine sans aucune ligne de planning compte 5 JOUR ABS.",
  "JOURS EN + : jours convertis au-delà de 5 dans la semaine.",
  "Sur le mois, les jours en plus compensent les jours d'absence : JOUR ABS et JOURS EN + ne gardent que le reste. Net = absences − jours en plus.",
  "Non calculé : « Aucun contrat », Extra sans ligne de planning, contrat de moins de 35 h, personne sans heure travaillée dans le mois. Arrivées, départs et longues absences : à vérifier à la main.",
]

const REASON: Record<Exclude<NoAbsReason, "ok">, string> = {
  "no-hours": "Aucune heure travaillée ce mois-ci : JOUR ABS non calculé.",
  "no-contract": "Aucun contrat sur ces semaines : JOUR ABS non calculé.",
  "part-time": "Contrat de moins de 35 h : JOUR ABS non calculé.",
  "outside-month": "Les semaines concernées ont moins de 4 jours dans le mois : JOUR ABS non calculé.",
}

const signed = (n: number) => (n > 0 ? "+" : n < 0 ? "−" : "") + formatEuro(Math.abs(n))

function AbsCell({ value, reason, strong }: { value: number | null; reason: NoAbsReason; strong?: boolean }) {
  if (value !== null) {
    return <span className={cn("tabular-nums", strong && "font-semibold")}>{formatNumber(value)}</span>
  }
  const text = reason === "ok" ? "" : REASON[reason]
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span tabIndex={0} aria-label={text} className="cursor-help rounded-sm text-muted-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none">
          —
        </span>
      </TooltipTrigger>
      <TooltipContent className="max-w-64">{text}</TooltipContent>
    </Tooltip>
  )
}

function DaysCell({ row }: { row: EmployeeRow }) {
  const differs = row.flags.includes("gap")
  return (
    <div className="flex flex-col items-end leading-tight">
      <span className="tabular-nums">{formatNumber(row.ruleDays)}</span>
      {differs ? (
        <span className="text-xs text-muted-foreground tabular-nums">
          système {row.systemDays === null ? "—" : formatNumber(row.systemDays)}
        </span>
      ) : null}
    </div>
  )
}

function LongCell({ row }: { row: EmployeeRow }) {
  if (row.longDays === 0 && row.duplicates === 0) return <span className="text-muted-foreground">0</span>
  return (
    <span className="inline-flex items-center justify-end gap-1.5 tabular-nums">
      {row.duplicates > 0 ? (
        <Tooltip>
          <TooltipTrigger asChild>
            <span tabIndex={0} aria-label="Créneau planifié deux fois" className="rounded-sm text-warning focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none">
              <TriangleAlert className="size-3.5" aria-hidden />
            </span>
          </TooltipTrigger>
          <TooltipContent className="max-w-64">
            {row.duplicates === 1 ? "Un créneau planifié deux fois" : `${row.duplicates} créneaux planifiés deux fois`} : à corriger dans le planning.
          </TooltipContent>
        </Tooltip>
      ) : null}
      {row.longDays}
    </span>
  )
}

function PrimeCell({ row }: { row: EmployeeRow }) {
  if (row.prime === null) return <span className="text-muted-foreground">—</span>
  const change = row.primeChange
  const up = row.flags.includes("primeUp")
  return (
    <div className="flex flex-col items-end leading-tight">
      <span className="tabular-nums">{formatEuro(row.prime)}</span>
      {change && change.delta !== 0 ? (
        <span className={cn("text-xs tabular-nums", up ? "font-semibold text-primary" : "text-muted-foreground")}>
          {change.previous === null ? "nouveau" : signed(change.delta)}
        </span>
      ) : null}
    </div>
  )
}

type Props = { result: ProcessResult; previous: PreviousMonth | null }

export function OverviewPanel({ result, previous }: Props) {
  const [query, setQuery] = useState("")
  const [onlyIssues, setOnlyIssues] = useState(false)
  const rows = useMemo(() => buildEmployeeRows(result, previous ? previous.summary.primes : null), [result, previous])
  const issues = rows.filter((r) => r.flags.some((f) => f !== "gap")).length
  const shown = filterEmployees(rows, query, onlyIssues)

  return (
    <div className="flex flex-col gap-5">
      <ViewTitle title="Résultat par employé">
        Ce qui sera écrit dans le fichier : JOUR ABS, JOURS EN + et net, avec ce qui mérite un coup d'œil.
      </ViewTitle>

      <div className="flex flex-wrap items-center gap-2">
        <label className="relative">
          <span className="sr-only">Chercher un employé</span>
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden />
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Chercher un employé"
            className="h-9 w-64 max-w-full rounded-md border border-input bg-card pr-3 pl-8 text-sm placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/40 focus-visible:outline-none"
          />
        </label>
        <Button variant={onlyIssues ? "default" : "outline"} aria-pressed={onlyIssues} onClick={() => setOnlyIssues((v) => !v)} size="lg">
          À vérifier ({issues})
        </Button>
        <span className="ml-auto text-sm text-muted-foreground tabular-nums" role="status">
          {shown.length} sur {rows.length}
        </span>
      </div>

      <div className="-mx-1 overflow-x-auto px-1">
        <Table className="min-w-[40rem]">
          <TableHeader>
            <TableRow>
              <TableHead>Employé</TableHead>
              <TableHead className="w-24 text-right">Jours</TableHead>
              <TableHead className="w-20 text-right">JOUR ABS</TableHead>
              <TableHead className="w-24 text-right">JOURS EN +</TableHead>
              <TableHead className="w-16 text-right">Net</TableHead>
              <TableHead className="w-16 text-right">≥ 9 h</TableHead>
              <TableHead className="w-28 text-right">Prime</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {shown.map((r) => (
              <TableRow key={r.name}>
                <TableCell className="py-2.5">
                  <div className="flex flex-col leading-tight">
                    <span className="font-medium">{r.name}</span>
                    <span className="text-xs text-muted-foreground">{r.contract}</span>
                  </div>
                </TableCell>
                <TableCell className="py-2.5 text-right">
                  <DaysCell row={r} />
                </TableCell>
                <TableCell className="py-2.5 text-right">
                  <AbsCell value={r.jourAbs} reason={r.reason} />
                </TableCell>
                <TableCell className="py-2.5 text-right">
                  <AbsCell value={r.joursEnPlus} reason={r.reason} />
                </TableCell>
                <TableCell className="py-2.5 text-right">
                  <AbsCell value={r.net} reason={r.reason} strong />
                </TableCell>
                <TableCell className="py-2.5 text-right">
                  <LongCell row={r} />
                </TableCell>
                <TableCell className="py-2.5 text-right">
                  <PrimeCell row={r} />
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
        {shown.length === 0 ? (
          <p className="py-10 text-center text-sm text-muted-foreground">Aucun employé ne correspond à cette recherche.</p>
        ) : null}
      </div>

      <RuleNotes items={RULES} />
    </div>
  )
}
