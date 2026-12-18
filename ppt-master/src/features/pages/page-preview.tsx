import { ImageIcon } from "lucide-react"
import type { CSSProperties } from "react"

import type { PickedPicture, PreviewGradient, PreviewShape, TemplatePage } from "@/lib/types"

import { drawnParagraphs, type PageDraft } from "./drafts"

const PLACEHOLDER_OPACITY = 0.4
const LINE_HEIGHT = 1.2
const INSET_X = "0.75cqw"
const INSET_Y = "0.35cqw"
const BULLET_INDENT = "1.1em"
const JUSTIFY = { top: "flex-start", middle: "center", bottom: "flex-end" } as const

const hex = (color: string | null, fallback: string) => (color ? `#${color}` : fallback)

/** OOXML measures a gradient's angle from "left to right" turning clockwise; CSS from "upwards": 90 degrees apart. */
const OOXML_TO_CSS_DEGREES = 90

const cssGradient = (gradient: PreviewGradient) =>
  `linear-gradient(${gradient.angle + OOXML_TO_CSS_DEGREES}deg, ${gradient.stops.map((s) => `#${s.color} ${s.pos * 100}%`).join(", ")})`

/** The template's typefaces (installed on the computer, as in PowerPoint), then a plain fallback. */
const fontFamilyOf = (fonts: string[] | undefined) => [...(fonts ?? []).map((name) => `"${name.replace(/"/g, "")}"`), "sans-serif"].join(", ")

/** The page as it will look, redrawn from the template's shapes and updated as the texts are typed. Approximate: text wraps a little differently in PowerPoint. */
export function PagePreview({ page, draft }: { page: TemplatePage; draft: PageDraft }) {
  const layout = page.layout
  if (!layout) {
    return (
      <div className="flex aspect-video items-center justify-center rounded border bg-muted/40 p-4 text-center text-xs text-muted-foreground">
        Aperçu indisponible pour ce modèle.
      </div>
    )
  }
  return (
    <div
      role="img"
      aria-label={`Aperçu de la page ${page.name || page.index}`}
      className="relative w-full overflow-hidden rounded border"
      style={{
        containerType: "inline-size",
        fontFamily: fontFamilyOf(layout.fonts),
        aspectRatio: `${1 / layout.ratio}`,
        background: layout.gradient ? cssGradient(layout.gradient) : hex(layout.background, "#ffffff"),
      }}
    >
      {layout.shapes.map((shape) => (
        <Shape
          key={shape.id}
          shape={shape}
          typed={draft.texts[String(shape.id)]}
          images={layout.images}
          chosen={draft.pictures[String(shape.id)]}
          isPhotoPlace={page.photos?.some((photo) => photo.id === shape.id) === true}
        />
      ))}
    </div>
  )
}

type ShapeProps = {
  shape: PreviewShape
  typed: string | undefined
  images: Record<string, string> | undefined
  /** The picture the person chose for this shape, when it is a photo place. */
  chosen: PickedPicture | undefined
  isPhotoPlace: boolean
}

function Shape({ shape, typed, images, chosen, isPhotoPlace }: ShapeProps) {
  const frame: CSSProperties = {
    position: "absolute",
    left: `${shape.x * 100}%`,
    top: `${shape.y * 100}%`,
    width: `${shape.w * 100}%`,
    height: `${shape.h * 100}%`,
    background: shape.gradient ? cssGradient(shape.gradient) : shape.fill ? `#${shape.fill}` : undefined,
    borderRadius: shape.round ? "50%" : undefined,
  }
  if (chosen) {
    // Cut to the place from its centre, as the build does.
    return <img src={chosen.thumbnail} alt="" style={{ ...frame, objectFit: "cover", background: undefined }} />
  }
  if (isPhotoPlace && shape.kind === "shape") {
    return (
      <div style={frame} className="flex items-center justify-center text-black/30">
        <ImageIcon className="size-1/4" aria-hidden />
      </div>
    )
  }
  if (shape.kind === "picture") {
    const source = shape.image ? images?.[shape.image] : undefined
    if (source) {
      return <img src={source} alt="" style={{ ...frame, objectFit: "fill", opacity: shape.opacity ?? 1 }} />
    }
    return (
      <div style={frame} className="flex items-center justify-center bg-muted text-muted-foreground">
        <ImageIcon className="size-1/4" aria-hidden />
      </div>
    )
  }
  const paragraphs = drawnParagraphs(shape, typed ?? "")
  return (
    <div style={{ ...frame, display: "flex", flexDirection: "column", justifyContent: JUSTIFY[shape.anchor ?? "top"], padding: `${INSET_Y} ${INSET_X}` }}>
      {paragraphs.map((p, position) => (
        <div
          key={position}
          style={{
            fontSize: `${p.size}cqw`,
            lineHeight: LINE_HEIGHT,
            fontWeight: p.bold ? 700 : 400,
            color: hex(p.color, "#000000"),
            textAlign: p.align,
            marginBottom: `${p.gap}cqw`,
            opacity: p.placeholder ? PLACEHOLDER_OPACITY : 1,
            overflowWrap: "anywhere",
            paddingLeft: p.bullet ? BULLET_INDENT : undefined,
            textIndent: p.bullet ? `-${BULLET_INDENT}` : undefined,
          }}
        >
          {p.bullet ? <span style={{ color: "#C00000" }}>{"•  "}</span> : null}
          {p.text}
        </div>
      ))}
    </div>
  )
}
