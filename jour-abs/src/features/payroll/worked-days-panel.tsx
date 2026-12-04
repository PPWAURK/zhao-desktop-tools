import { CircleCheck } from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import type { ReportRow } from "@/lib/jour-abs"

import { formatNumber } from "./format"
import { RuleNotes } from "./rule-notes"
import { ViewTitle } from "./view-title"

export const workedDayGaps = (report: ReportRow[]) => report.filter((r) => r.systemDays !== r.ruleDays)

const RULES = [
  "Heures cumulées d'une journée : 5 h ou plus = 1 jour ; plus de 2 h et moins de 5 h = 0,5 jour ; 2 h ou moins = 0 jour (tous contrats).",
  "Seuls les jours du 1er au dernier jour du mois sont comptés.",
  "« Système » est le nombre de jours travaillés de l'export ; « Selon la règle » est le décompte ci-dessus.",
]

export function WorkedDaysPanel({ report }: { report: ReportRow[] }) {
  const gaps = workedDayGaps(report)
  return (
    <div className="flex flex-col gap-6">
      <ViewTitle title="Jours travaillés à vérifier">
        Le décompte de l'export diffère de la règle. À titre d'information : aucun chiffre n'est modifié dans le fichier.
      </ViewTitle>
      {gaps.length === 0 ? (
        <Alert>
          <CircleCheck className="text-primary" />
          <AlertTitle>Jours travaillés conformes</AlertTitle>
          <AlertDescription>Pour tous les employés, le décompte du système correspond à la règle.</AlertDescription>
        </Alert>
      ) : (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Employé</TableHead>
              <TableHead className="w-32 text-right">Système</TableHead>
              <TableHead className="w-32 text-right">Selon la règle</TableHead>
              <TableHead className="w-28 text-right">Écart</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {gaps.map((r) => {
              const diff = typeof r.systemDays === "number" ? r.ruleDays - r.systemDays : null
              return (
                <TableRow key={r.name}>
                  <TableCell className="font-medium">{r.name}</TableCell>
                  <TableCell className="text-right tabular-nums">{r.systemDays === null ? "—" : formatNumber(r.systemDays)}</TableCell>
                  <TableCell className="text-right tabular-nums">{formatNumber(r.ruleDays)}</TableCell>
                  <TableCell className="text-right text-muted-foreground tabular-nums">
                    {diff === null ? "—" : (diff > 0 ? "+" : "") + formatNumber(diff)}
                  </TableCell>
                </TableRow>
              )
            })}
          </TableBody>
        </Table>
      )}
      <RuleNotes items={RULES} />
    </div>
  )
}
