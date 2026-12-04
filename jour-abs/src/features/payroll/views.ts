export type View = "employes" | "journees" | "primes" | "jours"

/** Shown in the side rail, in the order a person acts on them. */
export const VIEW_ORDER: View[] = ["employes", "journees", "primes", "jours"]

export const VIEW_LABEL: Record<View, string> = {
  employes: "Employés",
  journees: "Journées ≥ 9 h",
  primes: "Primes",
  jours: "Jours travaillés",
}

/** Number shown next to each view; null when it cannot be known yet (no previous month). */
export type ViewCounts = Record<View, number | null>
