import { useState } from "react"
import { ScaleIcon } from "lucide-react"

import { api } from "@/api/client"
import { useHub } from "@/api/store"
import type { StatsLine, StatsVerdict, StatsView } from "@/api/types"
import { useApi } from "@/api/use-api"
import { DocsLink, EmptyState, Mono, SectionTitle } from "@/components/app/page"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Pressable } from "@/components/ui/pressable"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { showError } from "@/lib/errors"
import { num } from "@/lib/format"
import { cn } from "@/lib/utils"

const VERDICT: Record<
  StatsVerdict,
  { label: string; variant: "default" | "destructive" | "outline" }
> = {
  better: { label: "Better with gittem", variant: "default" },
  worse: { label: "Worse with gittem", variant: "destructive" },
  no_difference: { label: "No difference found", variant: "outline" },
  too_few: { label: "Too few to say", variant: "outline" },
}

function amount(v: number | null): string {
  if (v === null) return "–"
  if (v >= 100) return num(Math.round(v))
  return v.toFixed(v >= 10 ? 1 : 2)
}

function Compared({
  title,
  about,
  other,
  lines,
}: {
  title: string
  about: string
  other: string
  lines: StatsLine[]
}) {
  return (
    <div className="flex flex-col gap-3">
      <SectionTitle>{title}</SectionTitle>
      <p className="-mt-1 max-w-prose text-xs text-muted-foreground">{about}</p>
      <div className="rounded-xl border bg-card">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Less is better</TableHead>
              <TableHead className="text-right">With gittem</TableHead>
              <TableHead className="text-right">{other}</TableHead>
              <TableHead>Result</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody className="tabular-nums">
            {lines.map((l) => (
              <TableRow key={l.key}>
                <TableCell>{l.label}</TableCell>
                <TableCell
                  className="text-right"
                  title={`${num(l.with_n)} agents`}
                >
                  {amount(l.with)}
                </TableCell>
                <TableCell
                  className="text-right"
                  title={`${num(l.other_n)} agents`}
                >
                  {amount(l.other)}
                </TableCell>
                <TableCell>
                  <Badge variant={VERDICT[l.verdict].variant}>
                    {VERDICT[l.verdict].label}
                  </Badge>
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </div>
    </div>
  )
}

function Weeks({ weeks }: { weeks: StatsView["weeks"] }) {
  return (
    <div className="flex flex-col gap-3">
      <SectionTitle>What it cost, by week</SectionTitle>
      <div className="rounded-xl border bg-card">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Week of</TableHead>
              <TableHead className="text-right">Agents</TableHead>
              <TableHead className="text-right">Tokens given to each</TableHead>
              <TableHead className="text-right">Wait per hook</TableHead>
              <TableHead className="text-right">Its tools failed</TableHead>
              <TableHead className="text-right">Complaints</TableHead>
              <TableHead className="text-right">Helped</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody className="tabular-nums">
            {[...weeks].reverse().map((w) => (
              <TableRow key={w.from}>
                <TableCell>{w.from}</TableCell>
                <TableCell className="text-right">{num(w.agents)}</TableCell>
                <TableCell className="text-right">
                  {num(Math.round(w.tokens))}
                </TableCell>
                <TableCell className="text-right">
                  {num(Math.round(w.ms))} ms
                </TableCell>
                <TableCell className="text-right">
                  {num(w.gittem_failed)} of {num(w.gittem_calls)}
                </TableCell>
                <TableCell className="text-right">
                  {num(w.complaints)}
                </TableCell>
                <TableCell className="text-right">{num(w.helped)}</TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </div>
    </div>
  )
}

const SHARES = [0, 5, 10, 25]

/** How agents' work went with gittem and without it. */
export function StatsTab() {
  const version = useHub((s) => s.statsVersion)
  const res = useApi(() => api.stats(), [version])
  const [busy, setBusy] = useState(false)
  const s = res.data

  const set = (to: { collect?: boolean; hold_back?: number }) => {
    setBusy(true)
    api
      .setStats(to)
      .then(res.reload, (e: unknown) => showError("Couldn't change it", e))
      .finally(() => setBusy(false))
  }

  if (!s)
    return res.error ? (
      <p className="text-sm text-destructive">{res.error}</p>
    ) : null
  const any = s.agents.with + s.agents.held + s.agents.without > 0
  return (
    <div data-slot="stats" className="flex flex-col gap-6">
      <div className="flex flex-col gap-3">
        <SectionTitle
          right={<DocsLink path="guide/stats.md">How it is counted</DocsLink>}
        >
          Does gittem help here?
        </SectionTitle>
        {s.error && <p className="text-sm text-destructive">{s.error}</p>}
        <div className="flex flex-wrap items-center gap-x-6 gap-y-3 rounded-xl border bg-card p-4">
          <p className="min-w-0 flex-1 basis-72 text-sm text-muted-foreground">
            {s.collect
              ? "Counting how agents' work goes, in all projects. Only numbers are kept, on this machine."
              : "Off. gittem can count how agents' work goes with it and without it. Only numbers are kept, on this machine."}
          </p>
          <Button
            size="sm"
            variant={s.collect ? "outline" : "default"}
            disabled={busy}
            onClick={() => set({ collect: !s.collect })}
          >
            {s.collect ? "Turn off" : "Turn on"}
          </Button>
          {s.collect && (
            <div className="flex basis-full flex-wrap items-center gap-3 border-t pt-3 text-sm">
              <span id="hold-back">Keep the hooks silent for</span>
              <div
                role="group"
                aria-labelledby="hold-back"
                className="flex gap-1 rounded-lg border p-0.5"
              >
                {[...new Set([...SHARES, s.hold_back])]
                  .sort((a, b) => a - b)
                  .map((p) => (
                    <Pressable
                      key={p}
                      aria-pressed={s.hold_back === p}
                      disabled={busy}
                      onClick={() => set({ hold_back: p })}
                      className={cn(
                        "rounded-md px-2.5 py-1 text-xs",
                        s.hold_back === p
                          ? "bg-muted font-medium text-foreground"
                          : "text-muted-foreground hover:text-foreground"
                      )}
                    >
                      {p === 0 ? "No agent" : `${p}% of agents`}
                    </Pressable>
                  ))}
              </div>
              <span className="text-xs text-muted-foreground">
                Chosen by chance. The only fair comparison, but those agents
                miss gittem's warnings.
              </span>
            </div>
          )}
        </div>
        {s.reading && (
          <p role="status" className="text-sm text-muted-foreground">
            Reading agents' files: {num(s.reading.done)} of {num(s.reading.of)}
          </p>
        )}
      </div>
      {s.held && (
        <Compared
          title="Hooks on, or silent"
          about="Chance decided which agents gittem stayed silent for, so a difference here is gittem's."
          other="Silent"
          lines={s.held}
        />
      )}
      {s.without && (
        <Compared
          title="With gittem, or without it"
          about="These agents worked at other times, on other tasks and with other models too, so a difference here is only a hint."
          other="Without"
          lines={s.without}
        />
      )}
      {s.weeks.length > 0 && <Weeks weeks={s.weeks} />}
      {any ? (
        <p className="text-xs text-muted-foreground">
          The last {s.days} days: {num(s.agents.with)} agents with gittem,{" "}
          {num(s.agents.held)} with its hooks silent, {num(s.agents.without)}{" "}
          without it. A subagent counts as one. {num(s.agents.short)} with under
          20 tool calls are left out.
        </p>
      ) : (
        s.collect &&
        !s.reading && (
          <EmptyState icon={ScaleIcon} title="Nothing counted yet">
            Counting is on, but no agent of the last {s.days} days is counted
            yet. An agent is counted an hour after its last action, and only
            Claude Code's files are read so far.
            {s.agents.short > 0 &&
              ` ${num(s.agents.short)} with under 20 tool calls are left out.`}{" "}
            In a shell: <Mono>gm stats</Mono>
          </EmptyState>
        )
      )}
    </div>
  )
}
