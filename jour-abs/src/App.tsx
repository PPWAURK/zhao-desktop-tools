import { TriangleAlert, X } from "lucide-react"

import { useFilePicker, useWindowFileDrop } from "@/components/file-drop"
import { useShortcut } from "@/components/use-shortcut"
import { Alert, AlertAction, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Toaster } from "@/components/ui/sonner"
import { ResultsScreen } from "@/features/payroll/results-screen"
import { StartScreen } from "@/features/payroll/start-screen"
import { usePayroll } from "@/features/payroll/use-payroll"
import { UpdateBanner } from "@/features/updates/update-banner"
import { useAppUpdate } from "@/features/updates/use-app-update"

export default function App() {
  const { state, openFiles, addPrevious, clearPrevious, dismissError } = usePayroll()
  const { month, busy } = state
  const picker = useFilePicker(openFiles, true)
  const appUpdate = useAppUpdate()
  const drag = useWindowFileDrop(busy ? null : openFiles)

  useShortcut("o", busy ? null : picker.open)

  const notices = (
    <>
      <UpdateBanner state={appUpdate.state} onInstall={appUpdate.install} onDismiss={appUpdate.dismiss} />
      {state.error ? (
        <div className="px-4 pt-4 sm:px-6 lg:px-10">
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertTitle>Impossible de traiter le fichier</AlertTitle>
            <AlertDescription>{state.error}</AlertDescription>
            <AlertAction>
              <Button variant="ghost" size="icon-sm" onClick={dismissError} aria-label="Fermer">
                <X />
              </Button>
            </AlertAction>
          </Alert>
        </div>
      ) : null}
    </>
  )

  return (
    <>
      {month ? (
        <ResultsScreen
          key={month.id}
          month={month}
          previous={state.previous}
          previousError={state.previousError}
          busy={busy}
          notices={notices}
          onOpen={picker.open}
          onAddPrevious={addPrevious}
          onClearPrevious={clearPrevious}
        />
      ) : (
        <StartScreen busy={busy} notices={notices} onAnalyze={openFiles} />
      )}
      {picker.input}

      {month && drag === "window" ? (
        <div className="pointer-events-none fixed inset-2 z-30 flex items-start justify-center rounded-xl border-2 border-dashed border-primary bg-primary/5 pt-16 animate-in fade-in-0 duration-150">
          <span className="rounded-full bg-primary px-4 py-1.5 text-sm font-medium text-primary-foreground shadow-sm">
            Relâchez pour ouvrir ces fichiers
          </span>
        </div>
      ) : null}

      <Toaster position="bottom-right" />
    </>
  )
}
