import { useState, type ReactNode } from "react"
import { CalendarCheck2, Clock4, FileSpreadsheet, Loader2, TrendingUp, Upload, X } from "lucide-react"

import { DropZone, useFilePicker } from "@/components/file-drop"
import { MOD_KEY } from "@/components/use-shortcut"
import { Button } from "@/components/ui/button"
import { Kbd } from "@/components/ui/kbd"
import { useAppVersion } from "@/lib/desktop"
import { cn } from "@/lib/utils"

import { checkFileNames } from "./months"

const CHECKS = [
  { icon: CalendarCheck2, text: "Ajoute les colonnes JOUR ABS à l'onglet « Fiche employés »." },
  { icon: Clock4, text: "Repère les journées de 9 h ou plus et les créneaux planifiés deux fois." },
  { icon: TrendingUp, text: "Signale les primes supérieures à 250 € en hausse sur le mois précédent." },
]

type SlotProps = {
  title: string
  hint: string
  file: File | null
  error: string | null
  disabled: boolean
  onFiles: (files: File[]) => void
  onClear: () => void
}

/** One of the two places a month's export goes. */
function FileSlot({ title, hint, file, error, disabled, onFiles, onClear }: SlotProps) {
  const picker = useFilePicker(onFiles)
  return (
    <div className="flex flex-col gap-1.5">
      <DropZone onFiles={onFiles} disabled={disabled} className={cn("bg-card", file && "border-solid border-primary/50 bg-accent/50")}>
        {file ? (
          <div className="flex items-center gap-3 px-4 py-3.5">
            <FileSpreadsheet className="size-5 shrink-0 text-primary" aria-hidden />
            <div className="flex min-w-0 flex-1 flex-col leading-tight">
              <span className="text-xs text-muted-foreground">{title}</span>
              <span className="truncate text-sm font-medium" data-selectable>
                {file.name}
              </span>
            </div>
            <Button variant="ghost" size="icon-sm" onClick={onClear} disabled={disabled} aria-label={`Retirer ${file.name}`}>
              <X />
            </Button>
          </div>
        ) : (
          <button
            type="button"
            onClick={picker.open}
            disabled={disabled}
            className="flex w-full items-center gap-3 rounded-xl px-4 py-3.5 text-left focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-none"
          >
            <Upload className="size-5 shrink-0 text-muted-foreground" aria-hidden />
            <span className="flex flex-1 flex-col leading-tight">
              <span className="text-sm font-medium">{title}</span>
              <span className="text-sm text-muted-foreground">{hint}</span>
            </span>
            <span className="text-sm font-medium text-primary">Choisir</span>
          </button>
        )}
      </DropZone>
      {picker.input}
      {error ? (
        <p className="text-sm text-destructive" role="alert">
          {error}
        </p>
      ) : null}
    </div>
  )
}

type Props = {
  busy: boolean
  /** Update banner and error messages, shown above the page. */
  notices: ReactNode
  onAnalyze: (files: File[]) => void
}

export function StartScreen({ busy, notices, onAnalyze }: Props) {
  const version = useAppVersion()
  const [current, setCurrent] = useState<File | null>(null)
  const [previous, setPrevious] = useState<File | null>(null)
  const [errors, setErrors] = useState<{ current: string | null; previous: string | null }>({ current: null, previous: null })

  // Two files dropped on one place are analysed at once; the app orders them by month.
  const stage = (slot: "current" | "previous") => (files: File[]) => {
    if (files.length > 1) return onAnalyze(files)
    const file = files[0]
    if (!file) return
    const problem = checkFileNames([file.name])
    setErrors((e) => ({ ...e, [slot]: problem }))
    if (problem) return
    if (slot === "current") setCurrent(file)
    else setPrevious(file)
  }

  const analyze = () => current && onAnalyze(previous ? [current, previous] : [current])

  return (
    <div className="flex min-h-svh flex-col">
      {notices}
      <div className="grid flex-1 lg:grid-cols-[minmax(0,1fr)_minmax(0,24rem)] xl:grid-cols-[minmax(0,1fr)_minmax(0,32rem)]">
        <div className="flex flex-col justify-center gap-8 px-6 py-10 sm:px-12 lg:px-16">
          <div className="flex max-w-xl flex-col gap-8">
            <div className="flex items-center gap-2.5">
              <img src="/logo.png" alt="" className="size-9 rounded-lg" />
              <span className="font-display text-2xl leading-none">Super Xiaona</span>
            </div>

            <div className="flex flex-col gap-3">
              <h1 className="font-display text-4xl leading-[1.05] sm:text-5xl">Contrôlez l'export du mois</h1>
              <p className="max-w-[52ch] text-base text-muted-foreground">
                Déposez l'export Excel du mois. Le fichier d'origine n'est jamais modifié : vous enregistrez une copie avec les colonnes JOUR ABS.
              </p>
            </div>

            <div className="flex flex-col gap-3">
              <FileSlot
                title="Mois à traiter"
                hint="Déposez l'export .xlsx ici"
                file={current}
                error={errors.current}
                disabled={busy}
                onFiles={stage("current")}
                onClear={() => setCurrent(null)}
              />
              <FileSlot
                title="Mois précédent (facultatif)"
                hint="Pour comparer les primes"
                file={previous}
                error={errors.previous}
                disabled={busy}
                onFiles={stage("previous")}
                onClear={() => setPrevious(null)}
              />
              <div className="flex items-center gap-3 pt-1">
                <Button size="lg" onClick={analyze} disabled={busy || !current} className="min-w-32">
                  {busy ? <Loader2 className="animate-spin" data-icon="inline-start" aria-hidden /> : null}
                  {busy ? "Lecture…" : "Analyser"}
                </Button>
                <span className="hidden items-center gap-1 text-xs text-muted-foreground sm:flex">
                  ou <Kbd>{MOD_KEY}</Kbd>
                  <Kbd>O</Kbd> pour choisir plusieurs fichiers
                </span>
              </div>
            </div>

            <ul className="flex flex-col gap-2.5" aria-label="Ce que fait l'outil">
              {CHECKS.map(({ icon: Icon, text }) => (
                <li key={text} className="flex items-start gap-2.5 text-sm">
                  <Icon className="mt-0.5 size-4 shrink-0 text-primary" aria-hidden />
                  {text}
                </li>
              ))}
            </ul>

            <p className="text-xs text-muted-foreground">
              Les fichiers sont traités sur cet ordinateur ; rien n'est envoyé sur internet.
              {version ? <span className="ml-2">Version {version}</span> : null}
            </p>
          </div>
        </div>

        <div className="hidden items-center justify-center bg-accent/70 p-8 lg:flex xl:p-10">
          <img
            src="/office.jpg"
            alt="Illustration : une employée sourit derrière son ordinateur portable, dans un bureau avec une plante et des classeurs."
            className="h-auto w-full rounded-xl"
          />
        </div>
      </div>
    </div>
  )
}
