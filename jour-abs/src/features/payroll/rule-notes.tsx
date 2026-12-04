import { ChevronRight } from "lucide-react"

/** How a view's figures are computed. Folded away so the figures come first. */
export function RuleNotes({ items }: { items: string[] }) {
  return (
    <details className="group text-sm text-muted-foreground">
      <summary className="flex w-fit cursor-pointer list-none items-center gap-1 rounded-sm py-1 font-medium text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none [&::-webkit-details-marker]:hidden">
        <ChevronRight className="size-4 transition-transform duration-150 group-open:rotate-90" aria-hidden />
        Comment c'est calculé
      </summary>
      <ul className="mt-2 flex max-w-[70ch] flex-col gap-1.5 pl-5">
        {items.map((item) => (
          <li key={item} className="list-disc">
            {item}
          </li>
        ))}
      </ul>
    </details>
  )
}
