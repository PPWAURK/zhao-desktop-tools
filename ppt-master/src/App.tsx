import { useState } from "react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Toaster } from "@/components/ui/sonner"
import { toast } from "sonner"

import { Credits } from "@/features/about/credits"
import { DeckCard } from "@/features/ai/deck-card"
import { KeyCard } from "@/features/ai/key-card"
import { TemplateCard } from "@/features/ai/template-card"
import { usePptMaster } from "@/features/job/use-ppt-master"
import { PagesCard } from "@/features/pages/pages-card"
import { SampleCard } from "@/features/sample/sample-card"
import { SetupCard } from "@/features/setup/setup-card"

export default function App() {
  const app = usePptMaster()
  const [how, setHow] = useState<"pages" | "paste">("pages")

  const reveal = (path: string) => {
    app.reveal(path).catch((e: unknown) => {
      toast.error("Impossible d'afficher le fichier", { description: typeof e === "string" ? e : undefined })
    })
  }

  const open = (path: string) => {
    app.openDeck(path).catch((e: unknown) => {
      toast.error("Impossible d'ouvrir la présentation", { description: typeof e === "string" ? e : undefined })
    })
  }

  return (
    <div className={`mx-auto flex min-h-svh w-full flex-col gap-6 px-5 py-8 ${how === "pages" ? "max-w-6xl" : "max-w-2xl"}`}>
      <header className="flex items-center gap-3">
        <img src="/app-icon.svg" alt="" className="size-11" />
        <div className="flex flex-col">
          <div className="flex items-center gap-2">
            <h1 className="font-display text-2xl leading-none">PPT Master</h1>
            <Badge variant="secondary">Version préliminaire</Badge>
          </div>
          <p className="text-sm text-muted-foreground">Créez des présentations PowerPoint modifiables avec l'IA.</p>
        </div>
      </header>

      <main className="flex flex-col gap-4">
        <SetupCard
          status={app.status}
          statusError={app.statusError}
          view={app.install}
          busy={app.busy}
          onInstall={() => void app.startInstall()}
          onCancel={app.cancel}
          onReveal={reveal}
        />
        <KeyCard
          status={app.key}
          disabled={app.busy}
          onSave={app.saveKey}
          onDelete={app.deleteKey}
          onOpenConsole={() => void app.openConsolePage()}
        />
        <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Façon de créer la présentation">
          <Button variant={how === "pages" ? "default" : "outline"} aria-pressed={how === "pages"} onClick={() => setHow("pages")}>
            Je remplis page par page
          </Button>
          <Button variant={how === "paste" ? "default" : "outline"} aria-pressed={how === "paste"} onClick={() => setHow("paste")}>
            Claude s'occupe des pages
          </Button>
        </div>
        {how === "pages" ? (
          <PagesCard
            ready={app.status?.ready === true}
            hasKey={app.key?.saved === true}
            busy={app.busy}
            template={app.template}
            onLoadPages={app.loadPages}
            onPickPicture={app.pickPicture}
            onBuild={app.buildPages}
            onPolish={app.polishPages}
            onOpen={open}
            onReveal={reveal}
          />
        ) : null}
        {how === "paste" ? (
          <DeckCard
            ready={app.status?.ready === true}
            hasKey={app.key?.saved === true}
            limits={app.limits}
            view={app.deck}
            busy={app.busy}
            deckPaths={app.madeDecks}
            template={app.template}
            onPickFiles={app.pickFiles}
            onStart={(brief, files, model, mode, polish) => void app.startDeck(brief, files, model, mode, polish)}
            onCancel={app.cancel}
            onOpen={open}
            onReveal={reveal}
          />
        ) : null}
        <details className="group">
          <summary className="cursor-pointer text-sm text-muted-foreground hover:text-foreground">
            Utiliser un autre modèle de présentation
          </summary>
          <div className="mt-3">
            <TemplateCard
              template={app.template}
              ready={app.status?.ready === true}
              disabled={app.busy}
              onPick={app.pickTemplate}
              onUseDefault={app.useDefaultTemplate}
              onRemove={app.removeTemplate}
            />
          </div>
        </details>
        <SampleCard
          ready={app.status?.ready === true}
          view={app.sample}
          busy={app.busy}
          deckPath={app.deckPath}
          onStart={() => void app.startSample()}
          onCancel={app.cancel}
          onReveal={reveal}
        />
      </main>

      <div className="mt-auto pt-4">
        <Credits onOpen={() => void app.openProjectPage()} />
      </div>
      <Toaster position="bottom-right" />
    </div>
  )
}
