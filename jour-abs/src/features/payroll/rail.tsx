import { CalendarX2, Check, Clock4, Download, FolderOpen, Loader2, TrendingUp, Users, type LucideIcon } from "lucide-react"

import { MOD_KEY } from "@/components/use-shortcut"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

import { formatMonth } from "./format"
import type { PreviousMonth } from "./use-payroll"
import { VIEW_LABEL, VIEW_ORDER, type View, type ViewCounts } from "./views"

const ICONS: Record<View, LucideIcon> = {
  employes: Users,
  journees: Clock4,
  primes: TrendingUp,
  jours: CalendarX2,
}

export type SavedState = { kind: "saved"; path: string } | { kind: "downloaded" } | null

type Props = {
  view: View
  counts: ViewCounts
  previous: PreviousMonth | null
  busy: boolean
  saving: boolean
  saved: SavedState
  version: string | null
  onView: (view: View) => void
  onSave: () => void
  onOpen: () => void
  onReveal: (path: string) => void
}

function NavItem({ id, active, count, onSelect }: { id: View; active: boolean; count: number | null; onSelect: () => void }) {
  const Icon = ICONS[id]
  const attention = id !== "employes" && count !== null && count > 0
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-current={active ? "page" : undefined}
      className={cn(
        "flex shrink-0 items-center gap-2.5 rounded-md px-2.5 py-2 text-left text-sm transition-colors duration-150",
        "focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-none",
        active ? "bg-sidebar-accent font-medium text-sidebar-accent-foreground" : "hover:bg-rail-hover"
      )}
    >
      <Icon className="size-4 shrink-0" aria-hidden />
      <span className="flex-1 whitespace-nowrap">{VIEW_LABEL[id]}</span>
      <span className={cn("min-w-6 text-right tabular-nums", attention && "font-semibold", !active && count === 0 && "opacity-60")}>
        {count === null ? "—" : count}
      </span>
    </button>
  )
}

function SaveStatus({ saved, onReveal }: { saved: SavedState; onReveal: (path: string) => void }) {
  if (!saved) {
    return <p className="text-xs text-rail-muted">Les colonnes JOUR ABS sont ajoutées à l'onglet « Fiche employés ».</p>
  }
  return (
    <p className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-rail-muted" role="status">
      <span className="flex items-center gap-1 font-medium text-sidebar-foreground">
        <Check className="size-3.5" aria-hidden />
        {saved.kind === "saved" ? "Enregistré" : "Téléchargement lancé"}
      </span>
      {saved.kind === "saved" ? (
        <button
          type="button"
          onClick={() => onReveal(saved.path)}
          className="underline underline-offset-2 hover:text-sidebar-foreground focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-none"
        >
          Afficher le fichier
        </button>
      ) : null}
    </p>
  )
}

/** Side rail on wide windows, top bar with a scrolling menu on narrow ones. */
export function Rail({ view, counts, previous, busy, saving, saved, version, onView, onSave, onOpen, onReveal }: Props) {
  return (
    <aside className="flex flex-col gap-3 border-b border-sidebar-border bg-sidebar p-3 text-sidebar-foreground lg:sticky lg:top-0 lg:h-svh lg:w-64 lg:shrink-0 lg:gap-5 lg:overflow-y-auto lg:border-r lg:border-b-0 lg:p-4">
      <div className="flex items-center gap-3 lg:flex-col lg:items-stretch lg:gap-4">
        <img
          src="/office.jpg"
          alt=""
          className="hidden aspect-[5/3] w-full rounded-lg object-cover object-[50%_40%] lg:block"
        />
        <div className="flex flex-1 items-center gap-2.5 lg:flex-none">
          <img src="/logo.png" alt="" className="size-8 rounded-md lg:hidden" />
          <span className="font-display text-xl leading-none">Super Xiaona</span>
        </div>
        <div className="flex items-center gap-2 lg:hidden">
          <Button variant="secondary" size="sm" onClick={onOpen} disabled={busy}>
            <FolderOpen data-icon="inline-start" aria-hidden />
            Ouvrir
          </Button>
          <SaveButton busy={busy} saving={saving} onSave={onSave} compact />
        </div>
      </div>

      <p className="hidden text-sm text-rail-muted lg:block">
        {previous ? (
          <>
            Primes comparées à <span className="font-medium text-sidebar-foreground">{formatMonth(previous.summary.period)}</span>
          </>
        ) : (
          "Pas de mois précédent pour comparer les primes."
        )}
      </p>

      <nav aria-label="Vérifications" className="-mx-1 flex gap-1 overflow-x-auto px-1 lg:mx-0 lg:flex-col lg:overflow-visible lg:px-0">
        {VIEW_ORDER.map((id) => (
          <NavItem key={id} id={id} active={view === id} count={counts[id]} onSelect={() => onView(id)} />
        ))}
      </nav>

      <div className="mt-auto hidden flex-col gap-3 lg:flex">
        <SaveButton busy={busy} saving={saving} onSave={onSave} />
        <SaveStatus saved={saved} onReveal={onReveal} />
        <button
          type="button"
          onClick={onOpen}
          disabled={busy}
          className="flex items-center gap-2 rounded-md px-1 py-1 text-left text-sm text-rail-muted hover:text-sidebar-foreground focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-none disabled:opacity-50"
        >
          <FolderOpen className="size-4" aria-hidden />
          <span className="flex-1">Ouvrir un autre mois</span>
          <span className="text-xs">{MOD_KEY} O</span>
        </button>
        {version ? <p className="text-xs text-rail-muted">Version {version}</p> : null}
      </div>
      <div className="lg:hidden">
        {saved ? <SaveStatus saved={saved} onReveal={onReveal} /> : null}
      </div>
    </aside>
  )
}

function SaveButton({ busy, saving, onSave, compact }: { busy: boolean; saving: boolean; onSave: () => void; compact?: boolean }) {
  return (
    <Button
      onClick={onSave}
      disabled={busy || saving}
      size={compact ? "default" : "lg"}
      className="bg-sidebar-primary text-sidebar-primary-foreground hover:bg-sidebar-primary/90 lg:w-full"
    >
      {saving ? <Loader2 className="animate-spin" data-icon="inline-start" aria-hidden /> : <Download data-icon="inline-start" aria-hidden />}
      Enregistrer
      {!compact ? <span className="ml-auto text-xs opacity-70">{MOD_KEY} S</span> : null}
    </Button>
  )
}
