import { useCallback, useRef, useState, type ReactNode } from "react"
import { toast } from "sonner"

import { useShortcut } from "@/components/use-shortcut"
import { revealFile, saveFile, useAppVersion } from "@/lib/desktop"
import { errorMessage } from "@/lib/excel"

import { Rail, type SavedState } from "./rail"
import { primeFindings } from "./primes-panel"
import type { PreviousMonth, ProcessedMonth } from "./use-payroll"
import type { View, ViewCounts } from "./views"
import { Workspace } from "./workspace"
import { workedDayGaps } from "./worked-days-panel"

type Props = {
  month: ProcessedMonth
  previous: PreviousMonth | null
  previousError: string | null
  busy: boolean
  /** Update banner and error messages, shown above the content. */
  notices: ReactNode
  onOpen: () => void
  onAddPrevious: (files: File[]) => void
  onClearPrevious: () => void
}

/**
 * Everything shown once a month is analysed. Rendered with `key={month.id}`, so opening another
 * month starts again on the first view with nothing saved.
 */
export function ResultsScreen({ month, previous, previousError, busy, notices, onOpen, onAddPrevious, onClearPrevious }: Props) {
  const [view, setView] = useState<View>("employes")
  const [calendarPlayed, setCalendarPlayed] = useState(false)
  const [saved, setSaved] = useState<SavedState>(null)
  const [saving, setSaving] = useState(false)
  const savingRef = useRef(false) // blocks a second save before the re-render lands
  const version = useAppVersion()
  const { result } = month

  const save = useCallback(async () => {
    if (busy || savingRef.current) return
    savingRef.current = true
    setSaving(true)
    try {
      const outcome = await saveFile(month.output.blob, month.output.name)
      if (outcome.kind === "saved") setSaved({ kind: "saved", path: outcome.path })
      else if (outcome.kind === "downloaded") setSaved({ kind: "downloaded" })
    } catch (e) {
      toast.error("Échec de l'enregistrement", { description: errorMessage(e, "erreur inconnue") })
    } finally {
      savingRef.current = false
      setSaving(false)
    }
  }, [month, busy])

  const reveal = useCallback((path: string) => {
    revealFile(path).catch((e) =>
      toast.error("Impossible d'afficher le fichier", { description: errorMessage(e, "fichier introuvable") })
    )
  }, [])

  useShortcut("s", save)

  const primes = primeFindings(result.primes, previous)
  const counts: ViewCounts = {
    employes: result.employees,
    journees: result.longDays.length,
    primes: primes === null ? null : primes.length,
    jours: workedDayGaps(result.report).length,
  }

  return (
    <div className="flex min-h-svh flex-col lg:flex-row">
      <Rail
        view={view}
        counts={counts}
        previous={previous}
        busy={busy}
        saving={saving}
        saved={saved}
        version={version}
        onView={setView}
        onSave={save}
        onOpen={onOpen}
        onReveal={reveal}
      />
      <div className="flex min-w-0 flex-1 flex-col">
        {notices}
        <main className="mx-auto w-full max-w-5xl flex-1 px-4 py-6 sm:px-6 lg:px-10 lg:py-9">
          <Workspace
            month={month}
            previous={previous}
            previousError={previousError}
            busy={busy}
            view={view}
            calendarPlayed={calendarPlayed}
            onCalendarPlayed={() => setCalendarPlayed(true)}
            onAddPrevious={onAddPrevious}
            onClearPrevious={onClearPrevious}
          />
        </main>
      </div>
    </div>
  )
}
