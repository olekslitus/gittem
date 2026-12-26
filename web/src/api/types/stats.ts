// Whether gittem helps (/api/stats). Shapes from docs/reference/api.md.

export type StatsVerdict = "better" | "worse" | "no_difference" | "too_few"

export interface StatsLine {
  key: string
  label: string
  with: number | null
  other: number | null
  with_n: number
  other_n: number
  /** With gittem, less the other: the range the difference is in. */
  range: [number, number] | null
  verdict: StatsVerdict
}

export interface StatsWeek {
  /** Its Monday, `2026-12-21`. */
  from: string
  agents: number
  tokens: number
  ms: number
  gittem_calls: number
  gittem_failed: number
  complaints: number
  helped: number
  failed: number | null
  rereads: number | null
  searches: number | null
}

export interface StatsView {
  collect: boolean
  /** Percent of agents the hooks stay silent for. */
  hold_back: number
  days: number
  agents: { with: number; held: number; without: number; short: number }
  reading: { done: number; of: number } | null
  held: StatsLine[] | null
  without: StatsLine[] | null
  weeks: StatsWeek[]
  error: string | null
  text: string
}
