import { CircleCheck, LayoutTemplate, Loader2, Trash2 } from "lucide-react"
import { useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import type { TemplateInfo } from "@/lib/types"

type Props = {
  template: TemplateInfo | null
  ready: boolean
  disabled: boolean
  onPick: () => Promise<TemplateInfo | null>
  onUseDefault: () => Promise<TemplateInfo>
  onRemove: () => Promise<void>
}

const messageOf = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Erreur inconnue")

/** The deck kept as a template: its pages are copied and their texts replaced, which is quick and cheap. */
export function TemplateCard({ template, ready, disabled, onPick, onUseDefault, onRemove }: Props) {
  const [working, setWorking] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const run = async (action: () => Promise<unknown>) => {
    setWorking(true)
    setError(null)
    try {
      await action()
    } catch (e) {
      setError(messageOf(e))
    } finally {
      setWorking(false)
    }
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>Modèle de présentation</CardTitle>
        <CardDescription>
          Utilisez le modèle par défaut (11 pages sobres, rouge et crème) ou choisissez une présentation déjà mise en page.
          Claude en réutilise les pages et n'y remplace que les textes : c'est rapide (environ une minute) et coûte
          quelques centimes.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {template ? (
          <Alert>
            <CircleCheck className="text-primary" />
            <AlertDescription>
              <span data-selectable className="block font-medium text-foreground">
                {template.name}
              </span>
              <span className="block">
                {template.pages} pages, {template.textBoxes} zones de texte à remplir
              </span>
            </AlertDescription>
          </Alert>
        ) : null}
        {error ? (
          <Alert variant="destructive">
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        ) : null}
        <div className="flex flex-wrap items-center gap-2">
          <Button variant={template ? "outline" : "default"} onClick={() => void run(onPick)} disabled={!ready || disabled || working}>
            {working ? <Loader2 className="animate-spin" data-icon="inline-start" aria-hidden /> : <LayoutTemplate data-icon="inline-start" aria-hidden />}
            {template ? "Changer de modèle" : "Choisir mon modèle"}
          </Button>
          <Button variant="outline" onClick={() => void run(onUseDefault)} disabled={!ready || disabled || working}>
            <LayoutTemplate data-icon="inline-start" aria-hidden />
            Utiliser le modèle par défaut
          </Button>
          {template ? (
            <Button variant="ghost" onClick={() => void run(onRemove)} disabled={disabled || working}>
              <Trash2 data-icon="inline-start" aria-hidden />
              Retirer
            </Button>
          ) : null}
        </div>
        {!ready ? <p className="text-xs text-muted-foreground">Installez d'abord les composants (étape 1).</p> : null}
      </CardContent>
    </Card>
  )
}
