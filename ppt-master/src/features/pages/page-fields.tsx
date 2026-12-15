import { ImagePlus, X } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import type { TemplatePage } from "@/lib/types"

import { isTooLong, lengthOf, photoLabel, roomFor, slotLabel, type PageDraft } from "./drafts"

type Props = {
  page: TemplatePage
  draft: PageDraft
  disabled: boolean
  onChange: (id: string, text: string) => void
  /** Asks for a picture for the photo place `id`. */
  onPickPicture: (id: string) => void
  onRemovePicture: (id: string) => void
}

/** The boxes of one page, each with what it is for, its example as a hint, and how much text it takes. */
export function PageFields({ page, draft, disabled, onChange, onPickPicture, onRemovePicture }: Props) {
  return (
    <div className="flex flex-col gap-3">
      {page.slots.map((slot, position) => {
        const id = String(slot.id)
        const text = draft.texts[id] ?? ""
        const label = slotLabel(slot, position)
        const hint = slot.sample.join(" / ")
        const tooLong = isTooLong(slot, text)
        const field = `${draft.key}-${id}`
        return (
          <div key={id} className="flex flex-col gap-1">
            <div className="flex items-baseline justify-between gap-2">
              <label htmlFor={field} className="text-xs font-medium">
                {label}
              </label>
              <span className={tooLong ? "text-xs font-medium text-destructive tabular-nums" : "text-xs text-muted-foreground tabular-nums"}>
                {lengthOf(text)} / {roomFor(slot, text)}
              </span>
            </div>
            {slot.paragraphs > 1 ? (
              <Textarea
                id={field}
                rows={Math.min(6, Math.max(3, slot.paragraphs))}
                value={text}
                placeholder={hint}
                disabled={disabled}
                aria-invalid={tooLong}
                onChange={(e) => onChange(id, e.target.value)}
              />
            ) : (
              <Input
                id={field}
                value={text}
                placeholder={hint}
                disabled={disabled}
                aria-invalid={tooLong}
                onChange={(e) => onChange(id, e.target.value)}
              />
            )}
            {tooLong ? <p className="text-xs text-destructive">Ce texte risque de déborder : raccourcissez-le.</p> : null}
          </div>
        )
      })}
      {(page.photos ?? []).map((photo, position) => {
        const id = String(photo.id)
        const chosen = draft.pictures[id]
        return (
          <div key={`photo-${id}`} className="flex flex-col gap-1">
            <span className="text-xs font-medium">{photoLabel(photo, position)}</span>
            <div className="flex items-center gap-2">
              {chosen ? (
                <img src={chosen.thumbnail} alt="" className={`size-12 shrink-0 border object-cover ${photo.round ? "rounded-full" : "rounded"}`} />
              ) : null}
              <Button variant="outline" size="sm" disabled={disabled} onClick={() => onPickPicture(id)}>
                <ImagePlus data-icon="inline-start" aria-hidden />
                {chosen ? "Changer l'image" : "Choisir une image"}
              </Button>
              {chosen ? (
                <>
                  <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">{chosen.name}</span>
                  <Button variant="ghost" size="icon-sm" aria-label="Retirer l'image" disabled={disabled} onClick={() => onRemovePicture(id)}>
                    <X aria-hidden />
                  </Button>
                </>
              ) : (
                <span className="text-xs text-muted-foreground">{photo.round ? "Rognée en rond." : "Rognée au format de la place."}</span>
              )}
            </div>
          </div>
        )
      })}
    </div>
  )
}
