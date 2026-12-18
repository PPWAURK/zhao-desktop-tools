import { useCallback, useEffect, useMemo, useState } from "react"

import { getBackend } from "@/lib/backend"
import type {
  DeckLimits,
  DeckMode,
  JobEvent,
  KeyStatus,
  ModelChoice,
  PageInput,
  PickedFile,
  Status,
  TemplateInfo,
} from "@/lib/types"

import {
  DECK_STAGES,
  failWith,
  idleView,
  INSTALL_STAGES,
  reduce,
  SAMPLE_STAGES,
  startView,
  type JobView,
} from "./job-state"

const messageOf = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Erreur inconnue")

/** Everything the window shows: component status, the two jobs, the last deck. */
export function usePptMaster() {
  const backend = useMemo(getBackend, [])
  const [status, setStatus] = useState<Status | null>(null)
  const [statusError, setStatusError] = useState<string | null>(null)
  const [install, setInstall] = useState<JobView>(() => idleView(INSTALL_STAGES))
  const [sample, setSample] = useState<JobView>(() => idleView(SAMPLE_STAGES))
  const [deckPath, setDeckPath] = useState<string | null>(null)
  const [deck, setDeck] = useState<JobView>(() => idleView(DECK_STAGES))
  const [madeDecks, setMadeDecks] = useState<string[]>([])
  const [key, setKey] = useState<KeyStatus | null>(null)
  const [limits, setLimits] = useState<DeckLimits | null>(null)
  const [template, setTemplate] = useState<TemplateInfo | null>(null)

  const refreshStatus = useCallback(async () => {
    try {
      setStatus(await backend.status())
      setStatusError(null)
    } catch (e) {
      setStatusError(messageOf(e))
    }
  }, [backend])

  useEffect(() => {
    let unlisten: (() => void) | undefined
    let disposed = false
    void backend
      .onEvent((event: JobEvent) => {
        const apply = event.job === "install" ? setInstall : event.job === "deck" ? setDeck : setSample
        apply((view) => reduce(view, event))
      })
      .then((off) => (disposed ? off() : (unlisten = off)))
    void refreshStatus()
    backend.keyStatus().then(setKey, () => setKey({ saved: false, hint: null }))
    backend.deckLimits().then(setLimits, () => undefined)
    backend.templateStatus().then(setTemplate, () => undefined)
    return () => {
      disposed = true
      unlisten?.()
    }
  }, [backend, refreshStatus])

  const startInstall = useCallback(async () => {
    setInstall(startView(INSTALL_STAGES))
    try {
      await backend.install()
    } catch (e) {
      setInstall((view) => failWith(view, messageOf(e)))
    } finally {
      await refreshStatus()
    }
  }, [backend, refreshStatus])

  const startSample = useCallback(async () => {
    setSample(startView(SAMPLE_STAGES))
    setDeckPath(null)
    try {
      setDeckPath(await backend.generateSample())
    } catch (e) {
      setSample((view) => failWith(view, messageOf(e)))
    }
  }, [backend])

  const saveKey = useCallback(
    async (value: string) => {
      setKey(await backend.saveApiKey(value))
    },
    [backend]
  )

  const deleteKey = useCallback(async () => {
    setKey(await backend.deleteApiKey())
  }, [backend])

  const pickFiles = useCallback(() => backend.pickSourceFiles(), [backend])

  const startDeck = useCallback(
    async (brief: string, files: PickedFile[], model: ModelChoice, mode: DeckMode, polish: boolean) => {
      setDeck(startView(DECK_STAGES))
      setMadeDecks([])
      const paths = files.map((f) => f.path)
      try {
        setMadeDecks(
          mode === "template"
            ? await backend.fillTemplate(brief, paths, model, polish)
            : await backend.generateDeck(brief, paths, model)
        )
      } catch (e) {
        setDeck((view) => failWith(view, messageOf(e)))
      }
    },
    [backend]
  )

  /** Resolves with the new template, or null when the user closed the picker. */
  const pickTemplate = useCallback(async () => {
    const picked = await backend.pickTemplate()
    if (picked) setTemplate(picked)
    return picked
  }, [backend])

  const useDefaultTemplate = useCallback(async () => {
    const info = await backend.useDefaultTemplate()
    setTemplate(info)
    return info
  }, [backend])

  /** The pages of the template in use. The template that ships with the app may be installed by this call. */
  const loadPages = useCallback(async () => {
    const pages = await backend.templatePages()
    backend.templateStatus().then(setTemplate, () => undefined)
    return pages
  }, [backend])

  const pickPicture = useCallback(() => backend.pickPicture(), [backend])
  const buildPages = useCallback((title: string, pages: PageInput[]) => backend.buildPages(title, pages), [backend])
  const polishPages = useCallback((pages: PageInput[]) => backend.polishPages(pages), [backend])

  const removeTemplate = useCallback(async () => {
    await backend.removeTemplate()
    setTemplate(null)
  }, [backend])

  return {
    key,
    limits,
    template,
    pickTemplate,
    loadPages,
    pickPicture,
    buildPages,
    polishPages,
    useDefaultTemplate,
    removeTemplate,
    deck,
    madeDecks,
    saveKey,
    deleteKey,
    pickFiles,
    startDeck,
    openDeck: (path: string) => backend.openDeck(path),
    openConsolePage: () => backend.openConsolePage(),
    status,
    statusError,
    install,
    sample,
    deckPath,
    busy: install.running || sample.running || deck.running,
    startInstall,
    startSample,
    cancel: () => void backend.cancel(),
    reveal: (path: string) => backend.reveal(path),
    openProjectPage: () => backend.openProjectPage(),
  }
}
