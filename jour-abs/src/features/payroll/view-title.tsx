import type { ReactNode } from "react"

/** Heading of a view: what it shows and what to do about it. */
export function ViewTitle({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="flex max-w-[70ch] flex-col gap-1">
      <h2 className="text-lg font-semibold tracking-tight">{title}</h2>
      {children ? <p className="text-sm text-muted-foreground">{children}</p> : null}
    </div>
  )
}
