const KIB = 1024
const MIB = KIB * 1024
const GIB = MIB * 1024
const decimal = new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 1 })
const integer = new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 0 })

/** "457 Mo", "1,5 Go" — French units. */
export function formatSize(bytes: number): string {
  if (bytes >= GIB) return `${decimal.format(bytes / GIB)} Go`
  if (bytes >= MIB) return `${integer.format(bytes / MIB)} Mo`
  if (bytes >= KIB) return `${integer.format(bytes / KIB)} Ko`
  return `${integer.format(bytes)} o`
}

/** Last part of a Mac or Windows path. */
export function fileNameOf(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path
}
