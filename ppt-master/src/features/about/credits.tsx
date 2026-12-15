import { ExternalLink } from "lucide-react"

import { Button } from "@/components/ui/button"

/** Credit to the open-source project this app is built on (required by its MIT license). */
export function Credits({ onOpen }: { onOpen: () => void }) {
  return (
    <footer className="flex flex-col items-start gap-1 text-xs text-muted-foreground">
      <p>
        PPT Master est basé sur le projet open source <span className="font-medium text-foreground">PPT Master</span> de
        Hugo He (licence MIT).
      </p>
      <Button variant="link" size="xs" className="h-auto p-0 text-xs" onClick={onOpen}>
        Voir le projet d'origine
        <ExternalLink data-icon="inline-end" aria-hidden />
      </Button>
    </footer>
  )
}
