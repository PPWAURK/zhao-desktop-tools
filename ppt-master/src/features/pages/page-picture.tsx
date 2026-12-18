import type { TemplatePage } from "@/lib/types"

import { pageLabel, type PageDraft } from "./drafts"
import { PagePreview } from "./page-preview"

/** A page with nothing typed: its preview shows the template's own example texts. */
const blankDraft = (page: TemplatePage): PageDraft => ({ key: `blank-${page.index}`, source: page.index, texts: {}, pictures: {} })

/** The picture of a template page in the list of page types: the page redrawn, or a plain tile when it cannot be. */
export function PagePicture({ page }: { page: TemplatePage }) {
  if (page.layout) return <PagePreview page={page} draft={blankDraft(page)} />
  return (
    <div className="flex aspect-video w-full flex-col items-center justify-center rounded border bg-muted/40 p-2 text-center text-xs text-muted-foreground">
      <span className="font-medium text-foreground">{pageLabel(page)}</span>
      <span>{page.slots.length > 1 ? `${page.slots.length} zones` : "1 zone"}</span>
    </div>
  )
}
