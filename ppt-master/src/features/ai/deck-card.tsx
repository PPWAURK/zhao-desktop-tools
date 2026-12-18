import { CircleCheck, FileText, FolderOpen, Loader2, Paperclip, Presentation, TriangleAlert, X } from "lucide-react"
import { useState } from "react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { fileNameOf } from "@/lib/format"
import type { DeckLimits, DeckMode, ModelChoice, PickedFile, TemplateInfo } from "@/lib/types"

import type { JobView } from "../job/job-state"
import { LogPanel } from "../job/log-panel"
import { StageList } from "../job/stage-list"

type Props = {
  ready: boolean
  hasKey: boolean
  limits: DeckLimits | null
  view: JobView
  busy: boolean
  deckPaths: string[]
  template: TemplateInfo | null
  onPickFiles: () => Promise<PickedFile[]>
  onStart: (brief: string, files: PickedFile[], model: ModelChoice, mode: DeckMode, polish: boolean) => void
  onCancel: () => void
  onOpen: (path: string) => void
  onReveal: (path: string) => void
}

const MODELS: { id: ModelChoice; name: string; hint: string }[] = [
  { id: "opus", name: "Opus", hint: "Meilleure qualité" },
  { id: "sonnet", name: "Sonnet", hint: "Plus rapide, environ deux fois moins cher" },
]

const MODES: { id: DeckMode; name: string; hint: string }[] = [
  { id: "template", name: "Avec un modèle", hint: "Les pages du modèle, avec vos textes. Environ une minute, quelques centimes." },
  { id: "free", name: "Création libre", hint: "Claude dessine chaque page. De 10 à 30 minutes, plusieurs dollars." },
]

/** The model that suits each way of working: filling a template needs little, drawing pages needs the best. */
const POLISH: { value: boolean; name: string; hint: string }[] = [
  { value: true, name: "Améliorer la rédaction", hint: "Claude reformule : plus clair, plus concis, fautes corrigées. Les faits et les chiffres ne changent pas." },
  { value: false, name: "Garder mon texte", hint: "Votre texte est repris tel quel, seules les fautes évidentes sont corrigées." },
]

const DEFAULT_MODEL: Record<DeckMode, ModelChoice> = { template: "sonnet", free: "opus" }

/** The brief, the documents, and the progress of the deck Claude is writing. */
export function DeckCard({
  ready,
  hasKey,
  limits,
  view,
  busy,
  deckPaths,
  template,
  onPickFiles,
  onStart,
  onCancel,
  onOpen,
  onReveal,
}: Props) {
  const [brief, setBrief] = useState("")
  const [files, setFiles] = useState<PickedFile[]>([])
  const [mode, setChosenMode] = useState<DeckMode>("template")
  const [polish, setPolish] = useState(true)
  const [model, setModel] = useState<ModelChoice>(DEFAULT_MODEL.template)
  const [pickError, setPickError] = useState<string | null>(null)

  const maxFiles = limits?.maxFiles ?? 10
  const maxChars = limits?.maxBriefChars ?? 20000
  const maxCost = mode === "template" ? (limits?.maxFillCostUsd ?? 2) : (limits?.maxCostUsd ?? 10)
  const showSteps = view.running || view.error !== null || view.done
  const canStart = ready && hasKey && brief.trim().length > 0 && !busy

  const chooseMode = (next: DeckMode) => {
    setChosenMode(next)
    setModel(DEFAULT_MODEL[next])
  }

  const pick = async () => {
    setPickError(null)
    try {
      const picked = await onPickFiles()
      const known = new Set(files.map((f) => f.path))
      const merged = [...files, ...picked.filter((f) => !known.has(f.path))]
      if (merged.length > maxFiles) setPickError(`Seuls les ${maxFiles} premiers documents sont gardés.`)
      setFiles(merged.slice(0, maxFiles))
    } catch (e) {
      setPickError(typeof e === "string" ? e : "Impossible d'ouvrir le sélecteur de fichiers.")
    }
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>3. Créer une présentation</CardTitle>
        <CardDescription>
          Écrivez votre contenu (ou ajoutez vos documents). La mise en page est faite pour vous, il n'y a rien à
          dessiner.
        </CardDescription>
      </CardHeader>

      <CardContent className="flex flex-col gap-4">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="brief">Votre contenu</Label>
          <Textarea
            id="brief"
            rows={5}
            maxLength={maxChars}
            placeholder="Collez ou écrivez votre contenu : les points à présenter, les chiffres, les messages clés. Exemple : Bilan RH de juin — 12 recrutements, formation sécurité terminée, objectif du mois prochain : réduire le délai d'intégration."
            value={brief}
            onChange={(e) => setBrief(e.target.value)}
            disabled={view.running}
          />
        </div>

        <div className="flex flex-col gap-2">
          <div className="flex items-center gap-2">
            <Button variant="outline" size="sm" onClick={() => void pick()} disabled={view.running || files.length >= maxFiles}>
              <Paperclip data-icon="inline-start" aria-hidden />
              Ajouter des documents
            </Button>
            <span className="text-xs text-muted-foreground">PDF, Word, Excel, PowerPoint, texte, images (max. {maxFiles})</span>
          </div>
          {pickError ? <p className="text-xs text-destructive">{pickError}</p> : null}
          {files.length > 0 ? (
            <ul className="flex flex-col gap-1" aria-label="Documents joints">
              {files.map((file) => (
                <li key={file.path} className="flex items-center gap-2 text-sm">
                  <FileText className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                  <span className="truncate" title={file.path}>
                    {file.name}
                  </span>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    className="ml-auto"
                    aria-label={`Retirer ${file.name}`}
                    disabled={view.running}
                    onClick={() => setFiles((current) => current.filter((f) => f.path !== file.path))}
                  >
                    <X aria-hidden />
                  </Button>
                </li>
              ))}
            </ul>
          ) : null}
        </div>

        {mode === "template" ? (
          <fieldset className="flex flex-col gap-2" disabled={view.running}>
            <legend className="mb-1 text-sm font-medium">Vos textes</legend>
            <div className="grid gap-2 sm:grid-cols-2">
              {POLISH.map((choice) => (
                <label
                  key={String(choice.value)}
                  className="flex cursor-pointer flex-col gap-0.5 rounded-lg border p-3 text-sm has-[:checked]:border-primary has-[:checked]:bg-primary/5 has-[:disabled]:cursor-default has-[:disabled]:opacity-60"
                >
                  <span className="flex items-center gap-2">
                    <input
                      type="radio"
                      name="polish"
                      checked={polish === choice.value}
                      onChange={() => setPolish(choice.value)}
                      className="accent-primary"
                    />
                    <span className="font-medium">{choice.name}</span>
                  </span>
                  <span className="pl-6 text-xs text-muted-foreground">{choice.hint}</span>
                </label>
              ))}
            </div>
          </fieldset>
        ) : null}

        <details className="rounded-lg border p-3 text-sm">
          <summary className="cursor-pointer font-medium">Options avancées</summary>
          <div className="mt-3 flex flex-col gap-4">
            <fieldset className="flex flex-col gap-2" disabled={view.running}>
              <legend className="mb-1 text-sm font-medium">Façon de travailler</legend>
              <div className="grid gap-2 sm:grid-cols-2">
                {MODES.map((m) => (
                  <label
                    key={m.id}
                    className="flex cursor-pointer flex-col gap-0.5 rounded-lg border p-3 text-sm has-[:checked]:border-primary has-[:checked]:bg-primary/5 has-[:disabled]:cursor-default has-[:disabled]:opacity-60"
                  >
                    <span className="flex items-center gap-2">
                      <input
                        type="radio"
                        name="mode"
                        value={m.id}
                        checked={mode === m.id}
                        onChange={() => chooseMode(m.id)}
                        className="accent-primary"
                      />
                      <span className="font-medium">{m.name}</span>
                    </span>
                    <span className="pl-6 text-xs text-muted-foreground">{m.hint}</span>
                  </label>
                ))}
              </div>
            </fieldset>

            <fieldset className="flex flex-col gap-2" disabled={view.running}>
              <legend className="mb-1 text-sm font-medium">Modèle</legend>
              <div className="grid gap-2 sm:grid-cols-2">
                {MODELS.map((m) => (
                  <label
                    key={m.id}
                    className="flex cursor-pointer flex-col gap-0.5 rounded-lg border p-3 text-sm has-[:checked]:border-primary has-[:checked]:bg-primary/5 has-[:disabled]:cursor-default has-[:disabled]:opacity-60"
                  >
                    <span className="flex items-center gap-2">
                      <input
                        type="radio"
                        name="model"
                        value={m.id}
                        checked={model === m.id}
                        onChange={() => setModel(m.id)}
                        className="accent-primary"
                      />
                      <span className="font-medium">{m.name}</span>
                    </span>
                    <span className="pl-6 text-xs text-muted-foreground">{m.hint}</span>
                  </label>
                ))}
              </div>
            </fieldset>
            {template ? (
              <p className="text-xs text-muted-foreground">
                Modèle utilisé : <span data-selectable>{template.name}</span>
              </p>
            ) : null}
          </div>
        </details>

        {showSteps ? <StageList view={view} /> : null}
        {view.usage && !view.done ? (
          <p className="text-xs text-muted-foreground tabular-nums" aria-live="polite">
            {view.running
              ? `Consommation estimée : ${view.usage} — la création s'arrête automatiquement vers ${maxCost} $.`
              : `Consommation estimée avant l'arrêt : ${view.usage}.`}
          </p>
        ) : null}

        {view.done && deckPaths.length > 0 ? (
          <Alert>
            <CircleCheck className="text-primary" />
            <AlertTitle>{deckPaths.length > 1 ? `${deckPaths.length} PowerPoint créés` : "PowerPoint créé"}</AlertTitle>
            <AlertDescription>
              {deckPaths.map((path) => (
                <span key={path} data-selectable className="block">
                  {fileNameOf(path)}
                </span>
              ))}
              {view.usage ? <span className="block text-xs tabular-nums">Coût estimé : {view.usage}</span> : null}
            </AlertDescription>
          </Alert>
        ) : null}
        {view.done && view.message ? (
          <Alert>
            <TriangleAlert />
            <AlertTitle>À relire avec attention</AlertTitle>
            <AlertDescription>{view.message}</AlertDescription>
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
            <Button onClick={() => onStart(brief, files, model, mode, polish)} disabled={!canStart}>
              <Presentation data-icon="inline-start" aria-hidden />
              {view.done ? "Créer une autre présentation" : "Créer la présentation"}
            </Button>
          )}
          {view.running ? <Loader2 className="size-4 animate-spin text-primary" aria-hidden /> : null}
          {deckPaths.length > 0 && !view.running ? (
            <>
              {deckPaths.length === 1 ? (
                <Button variant="outline" onClick={() => onOpen(deckPaths[0])}>
                  <Presentation data-icon="inline-start" aria-hidden />
                  Ouvrir
                </Button>
              ) : null}
              <Button variant="outline" onClick={() => onReveal(deckPaths[0])}>
                <FolderOpen data-icon="inline-start" aria-hidden />
                Afficher dans le dossier
              </Button>
            </>
          ) : null}
        </div>
        {!ready || !hasKey ? (
          <p className="text-xs text-muted-foreground">
            {!ready ? "Installez d'abord les composants (étape 1)." : "Enregistrez d'abord votre clé (étape 2)."}
          </p>
        ) : null}
      </CardContent>
    </Card>
  )
}
