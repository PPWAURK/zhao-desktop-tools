import type { JobEvent } from "@/lib/types"

export type StageStatus = "pending" | "running" | "done" | "failed"

export type StageView = {
  id: string
  label: string
  status: StageStatus
  /** 0–100 when the step reports it, otherwise null (shown as "in progress"). */
  percent: number | null
}

export type JobView = {
  stages: StageView[]
  running: boolean
  done: boolean
  error: string | null
  cancelled: boolean
  /** What is happening now, in one line. */
  detail: string
  /** The final success message. */
  message: string
  log: string[]
  /** What an AI job has used so far, such as "≈ 1,23 $ · 45 k tokens". */
  usage: string
}

export type StageDef = { id: string; label: string }

export const INSTALL_STAGES: StageDef[] = [
  { id: "uv", label: "Télécharger uv" },
  { id: "skill", label: "Télécharger PPT Master" },
  { id: "python", label: "Installer Python" },
  { id: "packages", label: "Installer les bibliothèques" },
  { id: "verify", label: "Vérifier l'installation" },
]

export const SAMPLE_STAGES: StageDef[] = [
  { id: "prepare", label: "Préparer l'exemple" },
  { id: "finalize", label: "Mettre en forme les pages" },
  { id: "check", label: "Contrôle qualité" },
  { id: "export", label: "Créer le PowerPoint" },
]

export const DECK_STAGES: StageDef[] = [
  { id: "prepare", label: "Préparer le dossier de travail" },
  { id: "design", label: "Claude crée la présentation" },
  { id: "deliver", label: "Enregistrer le PowerPoint" },
]

const MAX_LOG_LINES = 300
const MAX_DETAIL_CHARS = 140
/** The message the backend sends when the user stops a job. */
export const CANCELLED_MESSAGE = "Annulé"

const emptyView = (stages: StageDef[], running: boolean): JobView => ({
  stages: stages.map((s) => ({ ...s, status: "pending", percent: null })),
  running,
  done: false,
  error: null,
  cancelled: false,
  detail: "",
  message: "",
  log: [],
  usage: "",
})

export const idleView = (stages: StageDef[]): JobView => emptyView(stages, false)
export const startView = (stages: StageDef[]): JobView => emptyView(stages, true)

function updateStage(view: JobView, id: string, change: Partial<StageView>): JobView {
  if (!view.stages.some((s) => s.id === id)) return view
  return { ...view, stages: view.stages.map((s) => (s.id === id ? { ...s, ...change } : s)) }
}

function fail(view: JobView, stageId: string, message: string): JobView {
  const target = view.stages.some((s) => s.id === stageId) ? stageId : view.stages.find((s) => s.status === "running")?.id
  const marked = target ? updateStage(view, target, { status: "failed" }) : view
  return { ...marked, running: false, error: message, cancelled: message === CANCELLED_MESSAGE }
}

/** Applies one event from the backend; returns a new view and never changes the old one. */
export function reduce(view: JobView, event: JobEvent): JobView {
  switch (event.kind) {
    case "stage":
      // The step's own label already says what is happening; the detail shows the program's output.
      return { ...updateStage(view, event.stage, { status: "running", percent: null }), detail: "" }
    case "progress":
      return updateStage(view, event.stage, { percent: event.percent })
    case "log":
      return {
        ...view,
        detail: event.message.slice(0, MAX_DETAIL_CHARS),
        log: [...view.log, event.message].slice(-MAX_LOG_LINES),
      }
    case "usage":
      return { ...view, usage: event.message }
    case "stageDone":
      return updateStage(view, event.stage, { status: "done", percent: 100 })
    case "done":
      return { ...view, running: false, done: true, message: event.message, detail: "" }
    case "failed":
      return fail(view, event.stage, event.message)
  }
}

/** Shows an error that only came back as the command's result (no failure event). */
export function failWith(view: JobView, message: string): JobView {
  return view.error ? { ...view, running: false } : fail(view, "", message)
}
