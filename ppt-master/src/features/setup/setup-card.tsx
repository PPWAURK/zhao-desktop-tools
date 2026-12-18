import { CircleCheck, Download, FolderOpen, Loader2, TriangleAlert, X } from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { formatSize } from "@/lib/format"
import type { Status } from "@/lib/types"

import type { JobView } from "../job/job-state"
import { LogPanel } from "../job/log-panel"
import { StageList } from "../job/stage-list"

type Props = {
  status: Status | null
  statusError: string | null
  view: JobView
  busy: boolean
  onInstall: () => void
  onCancel: () => void
  onReveal: (path: string) => void
}

const APPROX_SIZE = "environ 450 Mo"

function Intro({ status, running }: { status: Status | null; running: boolean }) {
  if (running) return <CardDescription>Installation en cours. Vous pouvez laisser cette fenêtre ouverte.</CardDescription>
  if (status?.ready) {
    return (
      <CardDescription>
        PPT Master {status.skillVersion} est installé ({formatSize(status.sizeBytes)} sur le disque).
      </CardDescription>
    )
  }
  return (
    <CardDescription>
      PPT Master a besoin de Python et de quelques bibliothèques. Elles sont installées une seule fois, dans un dossier
      privé : le reste de l'ordinateur n'est pas modifié. Prévoyez {APPROX_SIZE}.
    </CardDescription>
  )
}

export function SetupCard({ status, statusError, view, busy, onInstall, onCancel, onReveal }: Props) {
  const ready = status?.ready === true
  const showSteps = view.running || view.error !== null

  return (
    <Card>
      <CardHeader>
        <CardTitle>1. Installer les composants</CardTitle>
        <Intro status={status} running={view.running} />
        {ready && !view.running ? (
          <CardAction>
            <Badge variant="secondary">
              <CircleCheck data-icon="inline-start" aria-hidden />
              Prêt
            </Badge>
          </CardAction>
        ) : null}
      </CardHeader>

      <CardContent className="flex flex-col gap-4">
        {status && !status.supported ? (
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertTitle>Ordinateur non pris en charge</AlertTitle>
            <AlertDescription>PPT Master fonctionne sur Windows (64 bits) et sur Mac.</AlertDescription>
          </Alert>
        ) : null}

        {statusError ? (
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertDescription>{statusError}</AlertDescription>
          </Alert>
        ) : null}

        {showSteps ? <StageList view={view} /> : null}

        {view.error && !view.cancelled ? (
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertTitle>L'installation s'est arrêtée</AlertTitle>
            <AlertDescription>{view.error}</AlertDescription>
          </Alert>
        ) : null}
        {view.cancelled ? <p className="text-sm text-muted-foreground">Installation annulée. Les étapes terminées sont conservées.</p> : null}

        <LogPanel lines={view.log} />

        <div className="flex flex-wrap items-center gap-2">
          {view.running ? (
            <Button variant="outline" onClick={onCancel}>
              <X data-icon="inline-start" aria-hidden />
              Annuler
            </Button>
          ) : null}
          {!view.running && !ready && status?.supported !== false ? (
            <Button onClick={onInstall} disabled={busy || status === null}>
              {status === null ? <Loader2 className="animate-spin" data-icon="inline-start" aria-hidden /> : <Download data-icon="inline-start" aria-hidden />}
              {view.error ? "Réessayer" : "Installer"}
            </Button>
          ) : null}
          {ready && !view.running && status ? (
            <Button variant="ghost" size="sm" onClick={() => onReveal(status.root)}>
              <FolderOpen data-icon="inline-start" aria-hidden />
              Afficher le dossier
            </Button>
          ) : null}
        </div>
      </CardContent>
    </Card>
  )
}
