import {
  ArrowDown,
  ArrowUp,
  CircleCheck,
  Copy,
  FolderOpen,
  Loader2,
  Plus,
  Presentation,
  Sparkles,
  Trash2,
  TriangleAlert,
  Undo2,
} from "lucide-react"
import { useEffect, useMemo, useState } from "react"
import { Maximize2, X } from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { fileNameOf } from "@/lib/format"
import type { PageInput, PickedPicture, PolishResult, TemplateInfo, TemplatePage } from "@/lib/types"

import {
  copyOf,
  emptyDraft,
  isTooLong,
  moved,
  pageLabel,
  restore,
  snippetOf,
  startingDeck,
  toInputs,
  withInputs,
  type PageDraft,
} from "./drafts"
import { PageFields } from "./page-fields"
import { PagePicture } from "./page-picture"
import { PagePreview } from "./page-preview"

type Props = {
  ready: boolean
  hasKey: boolean
  busy: boolean
  template: TemplateInfo | null
  onLoadPages: () => Promise<TemplatePage[]>
  onPickPicture: () => Promise<PickedPicture | null>
  onBuild: (title: string, pages: PageInput[]) => Promise<string>
  onPolish: (pages: PageInput[]) => Promise<PolishResult>
  onOpen: (path: string) => void
  onReveal: (path: string) => void
}

const SAVE_KEY = "ppt-master.pages.v1"
const DEFAULT_TITLE = "Présentation"

const messageOf = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Erreur inconnue")

/** Fill the pages of the template by hand: choose a page type, type the texts, build the deck. No AI needed. */
export function PagesCard({ ready, hasKey, busy, template, onLoadPages, onPickPicture, onBuild, onPolish, onOpen, onReveal }: Props) {
  const [pages, setPages] = useState<TemplatePage[]>([])
  const [drafts, setDrafts] = useState<PageDraft[]>([])
  const [title, setTitle] = useState(DEFAULT_TITLE)
  const [openKey, setOpenKey] = useState<string | null>(null)
  const [adding, setAdding] = useState(false)
  const [working, setWorking] = useState<"build" | "polish" | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [made, setMade] = useState<string | null>(null)
  const [before, setBefore] = useState<PageDraft[] | null>(null)
  const [cost, setCost] = useState<string | null>(null)
  const [loaded, setLoaded] = useState(false)
  const [enlarged, setEnlarged] = useState(false)

  const templateName = template?.name ?? null

  // The pages of the template, then the deck that was being filled the last time (or a starting one).
  useEffect(() => {
    if (!ready) return
    let cancelled = false
    onLoadPages().then(
      (found) => {
        if (cancelled) return
        setPages(found)
        const saved = readSaved()
        const kept = restore(saved?.pages, found)
        setDrafts(kept.length > 0 ? kept : startingDeck(found))
        setTitle(saved?.title || DEFAULT_TITLE)
        setLoaded(true)
      },
      (e: unknown) => !cancelled && setError(messageOf(e))
    )
    return () => {
      cancelled = true
    }
  }, [ready, onLoadPages, templateName])

  useEffect(() => {
    if (!loaded) return
    localStorage.setItem(SAVE_KEY, JSON.stringify({ title, pages: drafts.map(({ source, texts }) => ({ source, texts })) }))
  }, [loaded, title, drafts])

  const pageOf = useMemo(() => new Map(pages.map((p) => [p.index, p])), [pages])
  // The page the preview shows: the one being edited, else the first.
  const shown = drafts.find((d) => d.key === openKey) ?? drafts[0]
  const shownPage = shown ? pageOf.get(shown.source) : undefined
  const locked = working !== null || busy
  const tooLong = drafts.some((d) => pageOf.get(d.source)?.slots.some((s) => isTooLong(s, d.texts[String(s.id)] ?? "")))

  const edit = (key: string, id: string, text: string) => {
    setMade(null)
    setDrafts((current) => current.map((d) => (d.key === key ? { ...d, texts: { ...d.texts, [id]: text } } : d)))
  }

  const setPicture = (key: string, id: string, picture: PickedPicture | null) => {
    setMade(null)
    setDrafts((current) =>
      current.map((d) => {
        if (d.key !== key) return d
        const others = Object.fromEntries(Object.entries(d.pictures).filter(([picked]) => picked !== id))
        return { ...d, pictures: picture ? { ...others, [id]: picture } : others }
      })
    )
  }

  const pickPicture = async (key: string, id: string) => {
    setError(null)
    try {
      const picture = await onPickPicture()
      if (picture) setPicture(key, id, picture)
    } catch (e) {
      setError(messageOf(e))
    }
  }

  const add = (page: TemplatePage) => {
    const draft = emptyDraft(page)
    setDrafts((current) => [...current, draft])
    setOpenKey(draft.key)
    setAdding(false)
    setMade(null)
  }

  const change = (next: PageDraft[]) => {
    setDrafts(next)
    setMade(null)
  }

  const run = async (kind: "build" | "polish") => {
    setWorking(kind)
    setError(null)
    try {
      if (kind === "build") {
        setMade(await onBuild(title, toInputs(drafts)))
      } else {
        const result = await onPolish(toInputs(drafts))
        setBefore(drafts)
        setDrafts(withInputs(drafts, result.pages))
        setCost(result.usage)
        setMade(null)
      }
    } catch (e) {
      setError(messageOf(e))
    } finally {
      setWorking(null)
    }
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>3. Remplir page par page</CardTitle>
        <CardDescription>
          Choisissez les pages et écrivez le texte de chacune. La mise en page est déjà faite ; rien ne sort de votre
          ordinateur, sauf si vous demandez à Claude d'améliorer la rédaction.
        </CardDescription>
      </CardHeader>

      <CardContent className="grid gap-6 md:grid-cols-[minmax(0,5fr)_minmax(0,6fr)]">
        <div className="flex min-w-0 flex-col gap-4">
        {!ready ? <p className="text-sm text-muted-foreground">Installez d'abord les composants (étape 1).</p> : null}

        <div className="flex flex-col gap-1.5">
          <Label htmlFor="deck-title">Nom du fichier</Label>
          <Input id="deck-title" value={title} maxLength={60} disabled={locked} onChange={(e) => setTitle(e.target.value)} />
        </div>

        <ol className="flex flex-col gap-2" aria-label="Pages de la présentation">
          {drafts.map((draft, position) => {
            const page = pageOf.get(draft.source)
            if (!page) return null
            const isOpen = openKey === draft.key
            const snippet = snippetOf(draft, page)
            return (
              <li key={draft.key} className="rounded-lg border">
                <div className="flex items-center gap-1 p-2">
                  <button
                    type="button"
                    className="flex min-w-0 flex-1 items-baseline gap-2 rounded px-1 text-left text-sm focus-visible:outline-2 focus-visible:outline-ring"
                    aria-expanded={isOpen}
                    onClick={() => setOpenKey(isOpen ? null : draft.key)}
                  >
                    <span className="w-5 shrink-0 text-xs text-muted-foreground tabular-nums">{position + 1}</span>
                    <span className="shrink-0 font-medium">{pageLabel(page)}</span>
                    <span className="truncate text-xs text-muted-foreground">{snippet}</span>
                  </button>
                  <Button variant="ghost" size="icon-sm" aria-label="Monter la page" disabled={locked || position === 0} onClick={() => change(moved(drafts, position, -1))}>
                    <ArrowUp aria-hidden />
                  </Button>
                  <Button variant="ghost" size="icon-sm" aria-label="Descendre la page" disabled={locked || position === drafts.length - 1} onClick={() => change(moved(drafts, position, 1))}>
                    <ArrowDown aria-hidden />
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Dupliquer la page"
                    disabled={locked}
                    onClick={() => change([...drafts.slice(0, position + 1), copyOf(draft), ...drafts.slice(position + 1)])}
                  >
                    <Copy aria-hidden />
                  </Button>
                  <Button variant="ghost" size="icon-sm" aria-label="Supprimer la page" disabled={locked} onClick={() => change(drafts.filter((d) => d.key !== draft.key))}>
                    <Trash2 aria-hidden />
                  </Button>
                </div>
                {isOpen ? (
                  <div className="border-t p-3">
                    <PageFields
                      page={page}
                      draft={draft}
                      disabled={locked}
                      onChange={(id, text) => edit(draft.key, id, text)}
                      onPickPicture={(id) => void pickPicture(draft.key, id)}
                      onRemovePicture={(id) => setPicture(draft.key, id, null)}
                    />
                  </div>
                ) : null}
              </li>
            )
          })}
        </ol>
        {loaded && drafts.length === 0 ? <p className="text-sm text-muted-foreground">Ajoutez votre première page.</p> : null}

        {adding ? (
          <div className="flex flex-col gap-2 rounded-lg border p-3">
            <p className="text-sm font-medium">Quel type de page ?</p>
            <div className="grid max-h-[32rem] grid-cols-2 gap-3 overflow-y-auto sm:grid-cols-3">
              {pages.map((page) => (
                <button
                  key={page.index}
                  type="button"
                  className="flex flex-col gap-1 rounded-lg p-1 text-left text-xs hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring"
                  onClick={() => add(page)}
                >
                  <PagePicture page={page} />
                  <span className="font-medium">{pageLabel(page)}</span>
                </button>
              ))}
            </div>
            <Button variant="ghost" size="sm" className="self-start" onClick={() => setAdding(false)}>
              Annuler
            </Button>
          </div>
        ) : (
          <Button variant="outline" size="sm" className="self-start" disabled={locked || !loaded} onClick={() => setAdding(true)}>
            <Plus data-icon="inline-start" aria-hidden />
            Ajouter une page
          </Button>
        )}

        {tooLong ? (
          <Alert>
            <TriangleAlert />
            <AlertDescription>Certains textes sont plus longs que leur zone : ils risquent de déborder de la page.</AlertDescription>
          </Alert>
        ) : null}
        {cost && before ? (
          <p className="text-xs text-muted-foreground tabular-nums">Rédaction améliorée par Claude. Coût estimé : {cost}.</p>
        ) : null}
        {error ? (
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertTitle>Impossible de continuer</AlertTitle>
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        ) : null}
        {made ? (
          <Alert>
            <CircleCheck className="text-primary" />
            <AlertTitle>PowerPoint créé</AlertTitle>
            <AlertDescription>
              <span data-selectable>{fileNameOf(made)}</span>
            </AlertDescription>
          </Alert>
        ) : null}

        <div className="flex flex-wrap items-center gap-2">
          <Button disabled={!ready || locked || drafts.length === 0} onClick={() => void run("build")}>
            {working === "build" ? <Loader2 className="animate-spin" data-icon="inline-start" aria-hidden /> : <Presentation data-icon="inline-start" aria-hidden />}
            Créer le PowerPoint
          </Button>
          <Button variant="outline" disabled={!ready || !hasKey || locked || drafts.length === 0} onClick={() => void run("polish")}>
            {working === "polish" ? <Loader2 className="animate-spin" data-icon="inline-start" aria-hidden /> : <Sparkles data-icon="inline-start" aria-hidden />}
            Améliorer la rédaction
          </Button>
          {before ? (
            <Button
              variant="ghost"
              disabled={locked}
              onClick={() => {
                setDrafts(before)
                setBefore(null)
                setCost(null)
              }}
            >
              <Undo2 data-icon="inline-start" aria-hidden />
              Revenir à mon texte
            </Button>
          ) : null}
          {made ? (
            <>
              <Button variant="outline" onClick={() => onOpen(made)}>
                <Presentation data-icon="inline-start" aria-hidden />
                Ouvrir
              </Button>
              <Button variant="outline" onClick={() => onReveal(made)}>
                <FolderOpen data-icon="inline-start" aria-hidden />
                Afficher dans le dossier
              </Button>
            </>
          ) : null}
        </div>
        {!hasKey ? (
          <p className="text-xs text-muted-foreground">
            « Améliorer la rédaction » demande votre clé Anthropic (étape 2) ; le reste fonctionne sans.
          </p>
        ) : null}
        </div>

        <aside className="flex flex-col gap-2 md:sticky md:top-4 md:self-start" aria-label="Aperçu">
          <div className="flex items-center justify-between gap-2">
            <p className="text-sm font-medium">Aperçu{shownPage ? ` — page ${drafts.indexOf(shown!) + 1}, ${pageLabel(shownPage)}` : ""}</p>
            {shown && shownPage?.layout ? (
              <Button variant="ghost" size="sm" onClick={() => setEnlarged(true)}>
                <Maximize2 data-icon="inline-start" aria-hidden />
                Agrandir
              </Button>
            ) : null}
          </div>
          {shown && shownPage ? (
            <PagePreview page={shownPage} draft={shown} />
          ) : (
            <div className="flex aspect-video items-center justify-center rounded border border-dashed text-xs text-muted-foreground">
              Ajoutez une page pour la voir ici.
            </div>
          )}
          <p className="text-xs text-muted-foreground">
            Aperçu approximatif : dans PowerPoint, le texte peut passer à la ligne un peu différemment. Le texte gris est l'exemple du modèle.
          </p>
        </aside>

        {enlarged && shown && shownPage ? (
          <div
            role="dialog"
            aria-modal="true"
            aria-label="Aperçu agrandi"
            className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-6"
            onClick={() => setEnlarged(false)}
            onKeyDown={(e) => e.key === "Escape" && setEnlarged(false)}
          >
            <Button variant="secondary" size="icon" className="absolute top-4 right-4" aria-label="Fermer l'aperçu" autoFocus onClick={() => setEnlarged(false)}>
              <X aria-hidden />
            </Button>
            <div className="w-full max-w-[min(95vw,calc(90vh/0.5625))]" onClick={(e) => e.stopPropagation()}>
              <PagePreview page={shownPage} draft={shown} />
            </div>
          </div>
        ) : null}
      </CardContent>
    </Card>
  )
}

function readSaved(): { title?: string; pages?: unknown } | null {
  try {
    const raw = localStorage.getItem(SAVE_KEY)
    return raw ? (JSON.parse(raw) as { title?: string; pages?: unknown }) : null
  } catch {
    return null
  }
}
