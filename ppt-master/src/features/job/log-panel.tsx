/** The raw output of the programs, folded away unless the user wants to look. */
export function LogPanel({ lines }: { lines: string[] }) {
  if (lines.length === 0) return null
  return (
    <details className="rounded-lg border bg-muted/40">
      <summary className="cursor-pointer px-3 py-2 text-xs text-muted-foreground select-none">
        Détails techniques ({lines.length} lignes)
      </summary>
      <pre data-selectable className="max-h-48 overflow-auto px-3 pb-3 text-xs leading-relaxed whitespace-pre-wrap">
        {lines.join("\n")}
      </pre>
    </details>
  )
}
