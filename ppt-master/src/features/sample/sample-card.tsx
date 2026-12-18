import { CircleCheck, FileDown, FolderOpen, Presentation, TriangleAlert, X } from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { fileNameOf } from "@/lib/format"

import type { JobView } from "../job/job-state"
import { LogPanel } from "../job/log-panel"
import { StageList } from "../job/stage-list"

type Props = {
  ready: boolean
  view: JobView
  busy: boolean
  deckPath: string | null
  onStart: () => void
  onCancel: () => void
  onReveal: (path: string) => void
}

export function SampleCard({ ready, view, busy, deckPath, onStart, onCancel, onReveal }: Props) {
  const showSteps = view.running || view.error !== null || view.done

  return (
    <Card>
      <CardHeader>
        <CardTitle>Tester sans clé API</CardTitle>
        <CardDescription>
          Crée une présentation de 6 pages à partir d'un exemple officiel, pour vérifier que tout fonctionne. Le fichier
          est enregistré dans Documents › PPT Master.
        </CardDescription>
      </CardHeader>

      <CardContent className="flex flex-col gap-4">
        {showSteps ? <StageList view={view} /> : null}

        {view.done && deckPath ? (
          <Alert>
            <CircleCheck className="text-primary" />
            <AlertTitle>PowerPoint créé</AlertTitle>
            <AlertDescription>
              <span data-selectable>{fileNameOf(deckPath)}</span>
            </AlertDescription>
          </Alert>
        ) : null}

        {view.error && !view.cancelled ? (
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertTitle>La création s'est arrêtée</AlertTitle>
            <AlertDescription>{view.error}</AlertDescription>
          </Alert>
        ) : null}
        {view.cancelled ? <p className="text-sm text-muted-foreground">Création annulée.</p> : null}

        <LogPanel lines={view.log} />

        <div className="flex flex-wrap items-center gap-2">
          {view.running ? (
            <Button variant="outline" onClick={onCancel}>
              <X data-icon="inline-start" aria-hidden />
              Annuler
            </Button>
          ) : (
            <Button onClick={onStart} disabled={!ready || busy}>
              <Presentation data-icon="inline-start" aria-hidden />
              {view.done ? "Créer un autre exemple" : "Créer un PowerPoint d'exemple"}
            </Button>
          )}
          {deckPath && !view.running ? (
            <Button variant="outline" onClick={() => onReveal(deckPath)}>
              <FolderOpen data-icon="inline-start" aria-hidden />
              Afficher dans le dossier
            </Button>
          ) : null}
        </div>
        {!ready ? (
          <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
            <FileDown className="size-3.5" aria-hidden />
            Installez d'abord les composants (étape 1).
          </p>
        ) : null}
      </CardContent>
    </Card>
  )
}
