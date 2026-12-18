import { CircleCheck, ExternalLink, KeyRound, Loader2, Trash2 } from "lucide-react"
import { useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import type { KeyStatus } from "@/lib/types"

type Props = {
  status: KeyStatus | null
  disabled: boolean
  onSave: (key: string) => Promise<void>
  onDelete: () => Promise<void>
  onOpenConsole: () => void
}

const messageOf = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Erreur inconnue")

/** Where the user's Anthropic key is entered. The key goes to the system keychain, never back to the window. */
export function KeyCard({ status, disabled, onSave, onDelete, onOpenConsole }: Props) {
  const [value, setValue] = useState("")
  const [checking, setChecking] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [replacing, setReplacing] = useState(false)

  const saved = status?.saved === true
  const showForm = status !== null && (!saved || replacing)

  const save = async () => {
    setChecking(true)
    setError(null)
    try {
      await onSave(value)
      setValue("")
      setReplacing(false)
    } catch (e) {
      setError(messageOf(e))
    } finally {
      setChecking(false)
    }
  }

  const remove = async () => {
    setError(null)
    try {
      await onDelete()
    } catch (e) {
      setError(messageOf(e))
    }
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>2. Votre clé Anthropic</CardTitle>
        <CardDescription>
          Claude rédige la présentation avec votre propre compte Anthropic : vous payez uniquement ce que vous utilisez.
          La clé est conservée dans le trousseau sécurisé de votre ordinateur.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {saved && !replacing ? (
          <div className="flex flex-wrap items-center gap-2">
            <CircleCheck className="size-4 text-primary" aria-hidden />
            <span className="text-sm">
              Clé enregistrée <span className="text-muted-foreground tabular-nums">({status?.hint})</span>
            </span>
            <div className="ml-auto flex gap-2">
              <Button variant="outline" size="sm" disabled={disabled} onClick={() => setReplacing(true)}>
                Remplacer
              </Button>
              <Button variant="outline" size="sm" disabled={disabled} onClick={() => void remove()}>
                <Trash2 data-icon="inline-start" aria-hidden />
                Supprimer
              </Button>
            </div>
          </div>
        ) : null}

        {showForm ? (
          <form
            className="flex flex-col gap-3"
            onSubmit={(e) => {
              e.preventDefault()
              if (value.trim() && !checking) void save()
            }}
          >
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="api-key">Clé API</Label>
              <Input
                id="api-key"
                type="password"
                autoComplete="off"
                spellCheck={false}
                placeholder="sk-ant-…"
                value={value}
                onChange={(e) => setValue(e.target.value)}
                disabled={checking}
              />
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Button type="submit" disabled={!value.trim() || checking}>
                {checking ? (
                  <Loader2 data-icon="inline-start" className="animate-spin" aria-hidden />
                ) : (
                  <KeyRound data-icon="inline-start" aria-hidden />
                )}
                {checking ? "Vérification…" : "Enregistrer la clé"}
              </Button>
              {replacing ? (
                <Button
                  type="button"
                  variant="ghost"
                  disabled={checking}
                  onClick={() => {
                    setValue("")
                    setError(null)
                    setReplacing(false)
                  }}
                >
                  Annuler
                </Button>
              ) : null}
              <Button type="button" variant="link" className="ml-auto" onClick={onOpenConsole}>
                Créer une clé
                <ExternalLink data-icon="inline-end" aria-hidden />
              </Button>
            </div>
          </form>
        ) : null}

        {error ? (
          <Alert variant="destructive">
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        ) : null}
      </CardContent>
    </Card>
  )
}
