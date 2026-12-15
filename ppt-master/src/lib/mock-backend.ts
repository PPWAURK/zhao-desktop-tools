// A pretend backend so the screens can be developed in a plain browser (`pnpm dev`).
// It is only used when the app is not running inside Tauri and `import.meta.env.DEV` is true.
import type { Backend } from "./backend"
import mockPages from "./mock-pages.json"
import type { DeckLimits, JobEvent, JobName, KeyStatus, Status, TemplateInfo, TemplatePage } from "./types"

const STEP_MS = 700
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

// The pages of the template that ships with the app, as `template_pages` returns them.
const MOCK_PAGES = mockPages as TemplatePage[]

/** A small coloured picture standing for a chosen photo. */
function pretendPhoto(seed: number): string {
  const canvas = document.createElement("canvas")
  canvas.width = canvas.height = 240
  const context = canvas.getContext("2d")
  if (!context) return ""
  const hue = (seed * 67) % 360
  const gradient = context.createLinearGradient(0, 0, 240, 240)
  gradient.addColorStop(0, `hsl(${hue} 70% 55%)`)
  gradient.addColorStop(1, `hsl(${(hue + 60) % 360} 70% 30%)`)
  context.fillStyle = gradient
  context.fillRect(0, 0, 240, 240)
  context.fillStyle = "rgba(255,255,255,0.8)"
  context.beginPath()
  context.arc(120, 100, 40, 0, Math.PI * 2)
  context.fill()
  context.fillRect(60, 160, 120, 80)
  return canvas.toDataURL("image/jpeg", 0.7)
}

export function createMockBackend(): Backend {
  let pictureCount = 0
  let installed = false
  let key: KeyStatus = { saved: false, hint: null }
  let cancelled = false
  let template: TemplateInfo | null = null
  const handlers = new Set<(event: JobEvent) => void>()
  const emit = (job: JobName, kind: JobEvent["kind"], stage = "", message = "", percent: number | null = null) =>
    handlers.forEach((h) => h({ job, kind, stage, message, percent }))

  const step = async (job: JobName, stage: string, message: string, percentSteps = 0) => {
    if (cancelled) throw new Error("Annulé")
    emit(job, "stage", stage, message)
    for (let i = 1; i <= percentSteps; i++) {
      await sleep(STEP_MS / percentSteps)
      emit(job, "progress", stage, "", Math.round((i / percentSteps) * 100))
    }
    if (!percentSteps) {
      await sleep(STEP_MS)
      emit(job, "log", stage, "Using CPython 3.12.16 (simulation)")
    }
    emit(job, "stageDone", stage)
  }

  return {
    status: async (): Promise<Status> => ({
      ready: installed,
      supported: true,
      skillVersion: "6.11.0",
      sizeBytes: installed ? 457 * 1024 * 1024 : 0,
      root: "/simulation/ppt-master",
    }),
    install: async () => {
      cancelled = false
      try {
        await step("install", "uv", "Téléchargement de uv", 8)
        await step("install", "skill", "Téléchargement de PPT Master", 10)
        await step("install", "python", "Installation de Python")
        await step("install", "packages", "Installation des bibliothèques")
        await step("install", "verify", "Vérification de l'installation")
        installed = true
        emit("install", "done", "", "PPT Master est prêt.", 100)
      } catch (e) {
        emit("install", "failed", "", String((e as Error).message))
        throw e
      }
    },
    generateSample: async () => {
      cancelled = false
      await step("sample", "prepare", "Préparation de l'exemple")
      await step("sample", "finalize", "Mise en forme des pages")
      await step("sample", "check", "Contrôle qualité")
      await step("sample", "export", "Création du PowerPoint")
      emit("sample", "done", "", "Exemple créé : PPT Master - exemple.pptx", 100)
      return "/simulation/Documents/PPT Master/PPT Master - exemple.pptx"
    },
    keyStatus: async () => key,
    saveApiKey: async (value) => {
      await sleep(STEP_MS)
      if (!value.trim().startsWith("sk-ant-")) throw new Error("Cette clé n'est pas une clé Anthropic (elle commence par « sk-ant- »).")
      key = { saved: true, hint: `…${value.trim().slice(-4)}` }
      return key
    },
    deleteApiKey: async () => {
      key = { saved: false, hint: null }
      return key
    },
    deckLimits: async (): Promise<DeckLimits> => ({ maxCostUsd: 10, maxFillCostUsd: 2, maxBriefChars: 20000, maxFiles: 10 }),
    pickSourceFiles: async () => [{ path: "/simulation/rapport.pdf", name: "rapport.pdf" }],
    generateDeck: async () => {
      cancelled = false
      await step("deck", "prepare", "Préparation du dossier de travail")
      emit("deck", "stage", "design", "Claude crée la présentation")
      for (const [i, line] of ["Je lis le document.", "Je rédige la page 1 sur 3.", "Page écrite : 01.svg", "Outil : total_md_split.py"].entries()) {
        if (cancelled) throw new Error("Annulé")
        await sleep(STEP_MS)
        emit("deck", "log", "design", line)
        emit("deck", "usage", "", `≈ ${(0.4 * (i + 1)).toFixed(2).replace(".", ",")} $ · ${20 * (i + 1)} k tokens`)
      }
      emit("deck", "stageDone", "design")
      await step("deck", "deliver", "Enregistrement du PowerPoint")
      emit("deck", "done", "", "", 100)
      return ["/simulation/Documents/PPT Master/Bilan - renli.pptx", "/simulation/Documents/PPT Master/Bilan - caiwu.pptx"]
    },
    templateStatus: async () => template,
    pickTemplate: async () => {
      await sleep(STEP_MS)
      template = { name: "7月职能部门大会.pptx", pages: 26, textBoxes: 58 }
      return template
    },
    useDefaultTemplate: async () => {
      await sleep(STEP_MS)
      template = { name: "Modèle par défaut", pages: 11, textBoxes: 46 }
      return template
    },
    templatePages: async () => {
      template ??= { name: "Modèle par défaut", pages: 11, textBoxes: 46 }
      return MOCK_PAGES
    },
    pickPicture: async () => {
      await sleep(STEP_MS / 2)
      pictureCount += 1
      return { path: `/simulation/Images/photo-${pictureCount}.jpg`, name: `photo-${pictureCount}.jpg`, thumbnail: pretendPhoto(pictureCount) }
    },
    buildPages: async () => {
      await sleep(STEP_MS)
      return "/simulation/Documents/PPT Master/Présentation.pptx"
    },
    polishPages: async (pages) => {
      await sleep(STEP_MS * 2)
      const improved = pages.map((page) => ({
        ...page,
        texts: Object.fromEntries(Object.entries(page.texts).map(([id, lines]) => [id, lines.map((line) => (line ? `${line} (amélioré)` : line))])),
      }))
      return { pages: improved, usage: "≈ 0,01 $ · 3 k tokens" }
    },
    removeTemplate: async () => {
      template = null
    },
    fillTemplate: async () => {
      cancelled = false
      await step("deck", "prepare", "Lecture des documents")
      emit("deck", "stage", "design", "Claude choisit les pages et écrit les textes")
      await sleep(STEP_MS * 2)
      emit("deck", "usage", "", "≈ 0,04 $ · 18 k tokens")
      emit("deck", "stageDone", "design")
      await step("deck", "deliver", "Remplissage du modèle")
      emit("deck", "done", "", "", 100)
      return ["/simulation/Documents/PPT Master/Bilan RH.pptx"]
    },
    openDeck: async () => {},
    openConsolePage: async () => {},
    cancel: async () => {
      cancelled = true
      return true
    },
    reveal: async () => {},
    openProjectPage: async () => {},
    onEvent: async (handler) => {
      handlers.add(handler)
      return () => handlers.delete(handler)
    },
  }
}
