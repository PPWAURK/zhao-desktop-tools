import { Circle, CircleCheck, CircleX, Loader2 } from "lucide-react"

import { Progress } from "@/components/ui/progress"
import { cn } from "@/lib/utils"

import type { JobView, StageStatus, StageView } from "./job-state"

function StageIcon({ status }: { status: StageStatus }) {
  switch (status) {
    case "done":
      return <CircleCheck className="size-4 shrink-0 text-primary" aria-hidden />
    case "running":
      return <Loader2 className="size-4 shrink-0 animate-spin text-primary" aria-hidden />
    case "failed":
      return <CircleX className="size-4 shrink-0 text-destructive" aria-hidden />
    default:
      return <Circle className="size-4 shrink-0 text-muted-foreground/50" aria-hidden />
  }
}

function stageNote(stage: StageView): string {
  if (stage.status === "failed") return "Échec"
  if (stage.status !== "running") return ""
  return stage.percent === null ? "En cours" : `${stage.percent} %`
}

/** The steps of a job with the state of each one; the running step shows its progress and detail. */
export function StageList({ view }: { view: JobView }) {
  return (
    <ol className="flex flex-col gap-3" aria-label="Étapes">
      {view.stages.map((stage) => (
        <li key={stage.id} className="flex flex-col gap-1.5" aria-current={stage.status === "running" ? "step" : undefined}>
          <div className="flex items-center gap-2.5 text-sm">
            <StageIcon status={stage.status} />
            <span
              className={cn(
                stage.status === "pending" && "text-muted-foreground",
                stage.status === "failed" && "text-destructive"
              )}
            >
              {stage.label}
            </span>
            <span className="ml-auto text-xs text-muted-foreground tabular-nums">{stageNote(stage)}</span>
          </div>
          {stage.status === "running" ? (
            <div className="flex flex-col gap-1 pl-6.5">
              {stage.percent !== null ? <Progress value={stage.percent} aria-label={stage.label} /> : null}
              {view.detail ? <p className="truncate text-xs text-muted-foreground">{view.detail}</p> : null}
            </div>
          ) : null}
        </li>
      ))}
    </ol>
  )
}
