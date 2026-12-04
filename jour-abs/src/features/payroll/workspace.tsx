import { FileSpreadsheet } from "lucide-react"

import { cn } from "@/lib/utils"

import { formatMonth } from "./format"
import { LongDaysPanel } from "./long-days-panel"
import { OverviewPanel } from "./overview-panel"
import { PrimesPanel } from "./primes-panel"
import type { PreviousMonth, ProcessedMonth } from "./use-payroll"
import type { View } from "./views"
import { WorkedDaysPanel } from "./worked-days-panel"

type Props = {
  month: ProcessedMonth
  previous: PreviousMonth | null
  previousError: string | null
  busy: boolean
  view: View
  /** True once the long-days calendar has lit up for this month. */
  calendarPlayed: boolean
  onCalendarPlayed: () => void
  onAddPrevious: (files: File[]) => void
  onClearPrevious: () => void
}

/** Page header (month and file) plus the selected view. */
export function Workspace({ month, previous, previousError, busy, view, calendarPlayed, onCalendarPlayed, onAddPrevious, onClearPrevious }: Props) {
  const { result } = month
  return (
    <div
      aria-busy={busy || undefined}
      inert={busy}
      className={cn("flex flex-col gap-8 transition-opacity duration-200", busy && "pointer-events-none opacity-50")}
    >
      <header className="flex flex-col gap-2 border-b pb-5">
        <h1 className="font-display text-4xl leading-none capitalize">{formatMonth(result.period)}</h1>
        <p className="flex flex-wrap items-center gap-x-6 gap-y-1 text-sm text-muted-foreground">
          <span className="flex min-w-0 items-center gap-1.5">
            <FileSpreadsheet className="size-4 shrink-0" aria-hidden />
            <span className="truncate" data-selectable>
              {month.fileName}
            </span>
          </span>
          <span>{result.employees} employés</span>
        </p>
      </header>

      {view === "employes" ? <OverviewPanel result={result} previous={previous} /> : null}
      {view === "journees" ? (
        <LongDaysPanel
          period={result.period}
          longDays={result.longDays}
          duplicateShifts={result.duplicateShifts}
          animate={!calendarPlayed}
          onPlayed={onCalendarPlayed}
        />
      ) : null}
      {view === "primes" ? (
        <PrimesPanel
          current={result}
          previous={previous}
          previousError={previousError}
          onAddPrevious={onAddPrevious}
          onClearPrevious={onClearPrevious}
        />
      ) : null}
      {view === "jours" ? <WorkedDaysPanel report={result.report} /> : null}
    </div>
  )
}
