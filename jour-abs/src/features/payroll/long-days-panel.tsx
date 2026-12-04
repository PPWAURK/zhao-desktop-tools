import { useEffect, useMemo, useState, type CSSProperties } from "react"
import { CircleCheck, TriangleAlert } from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import type { DuplicateShift, LongDay, Period } from "@/lib/jour-abs"
import { cn } from "@/lib/utils"

import { formatDay, formatHours, groupLongDays, type LongDayGroup } from "./format"
import { intensity, monthDays, placeByDay, type GridDay } from "./month-grid"
import { RuleNotes } from "./rule-notes"
import { ViewTitle } from "./view-title"

const RULES = [
  "Total des heures travaillées d'une même journée (colonne « Heures Travaillées », tous services cumulés), égal ou supérieur à 9 h.",
  "Créneau planifié deux fois (les services se recouvrent sur au moins la moitié du plus court) : compté une seule fois, en gardant le service le plus court.",
  "Seuls les jours du 1er au dernier jour du mois sont comptés.",
]

const LEVEL_CLASS = { 1: "bg-grid-1", 2: "bg-grid-2", 3: "bg-grid-3" } as const
const EMPTY_WEEKDAY = "bg-muted"
const EMPTY_WEEKEND = "bg-border/70"
/** Rows light up one after the other; the whole effect stays under a second. */
const ROW_DELAY_MS = 45
const CELL_DELAY_MS = 6
const MAX_DELAY_MS = 700

function dayHint(day: LongDay): string {
  const base = `${formatDay(day.date)}, ${formatHours(day.hours)}`
  if (day.exportHours !== day.hours) return `${base}. Créneau en double compté une seule fois : l'export compte ${formatHours(day.exportHours)}.`
  if (day.overlap) return `${base}. Deux services se chevauchent en partie dans le planning : à vérifier.`
  return base
}

function Cell({ day, long, row, play }: { day: GridDay; long: LongDay | undefined; row: number; play: boolean }) {
  if (!long) return <span aria-hidden className={cn("aspect-square rounded-[2px]", day.isWeekend ? EMPTY_WEEKEND : EMPTY_WEEKDAY)} />
  const delay = Math.min(row * ROW_DELAY_MS + (day.day - 1) * CELL_DELAY_MS, MAX_DELAY_MS)
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span
          role="img"
          tabIndex={0}
          aria-label={dayHint(long)}
          style={{ "--d": `${delay}ms` } as CSSProperties}
          className={cn(
            "aspect-square rounded-[2px] focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
            LEVEL_CLASS[intensity(long.hours)],
            play && "pixel-on",
            long.overlap && "ring-2 ring-warning ring-inset"
          )}
        />
      </TooltipTrigger>
      <TooltipContent className="max-w-64">{dayHint(long)}</TooltipContent>
    </Tooltip>
  )
}

function Calendar({ days, groups, play }: { days: GridDay[]; groups: LongDayGroup[]; play: boolean }) {
  const columns = `11rem repeat(${days.length}, minmax(0, 1fr)) 2.75rem 4.5rem`
  return (
    <div className="overflow-x-auto">
      <div className="grid min-w-[48rem] items-center gap-x-[3px] gap-y-[5px]" style={{ gridTemplateColumns: columns }}>
        <span className="sr-only">Employé</span>
        <span aria-hidden />
        {days.map((d) => (
          <span key={d.day} aria-hidden className={cn("text-center text-[10px] leading-none tabular-nums", d.isWeekend ? "font-semibold text-foreground" : "text-muted-foreground")}>
            {d.day}
          </span>
        ))}
        <span className="text-right text-xs text-muted-foreground">Jours</span>
        <span className="text-right text-xs text-muted-foreground">Max</span>

        {groups.map((g, row) => {
          const byDay = placeByDay(g.days)
          return (
            <div key={g.name} role="group" aria-label={`${g.name}, ${g.days.length} journées`} className="contents">
              <span className="truncate pr-2 text-sm font-medium" title={g.name}>
                {g.name}
              </span>
              {days.map((d) => (
                <Cell key={d.day} day={d} long={byDay.get(d.day)} row={row} play={play} />
              ))}
              <span className="text-right text-sm tabular-nums">{g.days.length}</span>
              <span className="text-right text-sm tabular-nums">{formatHours(g.maxHours)}</span>
            </div>
          )
        })}
      </div>
    </div>
  )
}

function Legend() {
  const swatch = "size-3.5 rounded-[2px]"
  return (
    <ul className="flex flex-wrap items-center gap-x-5 gap-y-2 text-xs text-muted-foreground" aria-label="Légende">
      {([["bg-grid-1", "9 à 10 h"], ["bg-grid-2", "10 à 11 h"], ["bg-grid-3", "11 h et plus"]] as const).map(([cls, label]) => (
        <li key={label} className="flex items-center gap-1.5">
          <span className={cn(swatch, cls)} aria-hidden />
          {label}
        </li>
      ))}
      <li className="flex items-center gap-1.5">
        <span className={cn(swatch, "bg-grid-2 ring-2 ring-warning ring-inset")} aria-hidden />
        Services qui se chevauchent
      </li>
      <li className="flex items-center gap-1.5">
        <span className={cn(swatch, EMPTY_WEEKEND)} aria-hidden />
        Week-end
      </li>
    </ul>
  )
}

function DuplicateShifts({ shifts }: { shifts: DuplicateShift[] }) {
  return (
    <section className="flex flex-col gap-3 rounded-lg bg-warning-surface px-4 py-4 text-foreground" aria-labelledby="duplicates-title">
      <div className="flex flex-col gap-1">
        <h3 id="duplicates-title" className="flex items-center gap-2 text-sm font-semibold text-warning">
          <TriangleAlert className="size-4" aria-hidden />
          Créneaux planifiés deux fois
        </h3>
        <p className="max-w-[70ch] text-sm">
          Le même créneau figure deux fois dans le planning. Ici, seul le service le plus court est compté ; l'export les compte tous les deux. À corriger dans le planning.
        </p>
      </div>
      <Table>
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead>Employé</TableHead>
            <TableHead>Jour</TableHead>
            <TableHead>Service en double</TableHead>
            <TableHead className="w-24 text-right">Retenu</TableHead>
            <TableHead className="w-24 text-right">Export</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {shifts.map((s) => (
            <TableRow key={`${s.name}-${s.date}-${s.start}-${s.poste}`} className="hover:bg-transparent">
              <TableCell className="font-medium">{s.name}</TableCell>
              <TableCell className="tabular-nums">{formatDay(s.date)}</TableCell>
              <TableCell>
                {s.poste || "Service"}, {s.start}–{s.end}{" "}
                <span className="text-muted-foreground tabular-nums">({formatHours(s.hours)})</span>
              </TableCell>
              <TableCell className="text-right font-medium tabular-nums">{formatHours(s.dayHours)}</TableCell>
              <TableCell className="text-right text-muted-foreground tabular-nums line-through decoration-muted-foreground/60">{formatHours(s.exportHours)}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </section>
  )
}

type Props = {
  period: Period
  longDays: LongDay[]
  duplicateShifts: DuplicateShift[]
  /** True until the calendar has lit up once for this month. */
  animate: boolean
  onPlayed: () => void
}

export function LongDaysPanel({ period, longDays, duplicateShifts, animate, onPlayed }: Props) {
  const [play] = useState(animate) // decided at mount, so later re-renders never cut the animation short
  useEffect(() => onPlayed(), [onPlayed])
  const days = useMemo(() => monthDays(period), [period])
  const groups = useMemo(() => groupLongDays(longDays), [longDays])
  const overlaps = longDays.filter((d) => d.overlap).length

  return (
    <div className="flex flex-col gap-6">
      <ViewTitle title="Journées de 9 h ou plus">
        Heures d'une même journée, tous services cumulés. Chaque carré est un jour du mois ; plus il est foncé, plus la journée est longue.
      </ViewTitle>

      {duplicateShifts.length > 0 ? <DuplicateShifts shifts={duplicateShifts} /> : null}

      {groups.length === 0 ? (
        <Alert>
          <CircleCheck className="text-primary" />
          <AlertTitle>Aucune journée de 9 h ou plus</AlertTitle>
          <AlertDescription>Personne ne travaille 9 h ou plus sur une journée ce mois-ci.</AlertDescription>
        </Alert>
      ) : (
        <div className="flex flex-col gap-4">
          <Calendar days={days} groups={groups} play={play} />
          <Legend />
          {overlaps > 0 ? (
            <p className="flex items-center gap-2 text-sm text-warning">
              <TriangleAlert className="size-4 shrink-0" aria-hidden />
              {overlaps === 1 ? "1 journée contient" : `${overlaps} journées contiennent`} des services qui se chevauchent : survolez les carrés cerclés de jaune pour le détail.
            </p>
          ) : null}
        </div>
      )}

      <RuleNotes items={RULES} />
    </div>
  )
}
