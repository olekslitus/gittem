import { useEffect } from "react"

import { api } from "@/api/client"
import type { HeavyJob } from "@/api/types"
import { useApi } from "@/api/use-api"
import { DocsLink, SectionTitle } from "@/components/app/page"
import { Badge } from "@/components/ui/badge"
import { duration, num } from "@/lib/format"
import { useNow } from "@/lib/use-now"

function Row({ job, now }: { job: HeavyJob; now: number }) {
  const since = job.started ?? job.since
  return (
    <li className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 px-4 py-3 text-sm">
      <span className="flex min-w-0 flex-col">
        <span className="truncate font-mono text-xs">{job.command}</span>
        <span className="truncate text-xs text-muted-foreground">
          {job.agent ?? "You"} in {job.cwd}
          {job.kind === "memory" && " · needs the memory"}
        </span>
      </span>
      <span className="flex items-center gap-2 text-xs text-muted-foreground">
        {job.expected ? `usually takes ${duration(job.expected)}` : null}
        <Badge variant={job.started ? "outline" : "secondary"}>
          {job.started ? "running" : "waiting"} for{" "}
          {duration(Math.max(0, now - since))}
        </Badge>
      </span>
    </li>
  )
}

/** Builds and test suites that run in turn on this machine. */
export function HeavyWorkSection() {
  const { data, reload } = useApi(() => api.turns(), [])
  const now = useNow()
  // The queue is files that the jobs hold, so no event says when it changes.
  useEffect(() => {
    const t = window.setInterval(() => {
      if (!document.hidden) reload()
    }, 5000)
    return () => window.clearInterval(t)
  }, [reload])
  if (!data) return null
  const jobs = [...data.running, ...data.waiting]
  return (
    <section className="flex flex-col gap-3">
      <div className="mt-2 flex items-center justify-between gap-4">
        <SectionTitle>Heavy work</SectionTitle>
        <DocsLink path="guide/heavy-work.md">How turns work</DocsLink>
      </div>
      <p className="max-w-3xl text-xs text-muted-foreground">
        {data.at_once === 0
          ? "Heavy work doesn't wait for its turn on this machine (heavy_at_once = 0)."
          : `Builds and test suites started with gm run --heavy run ${num(data.at_once)} at a time on this machine; the others wait in line.`}
      </p>
      {jobs.length > 0 ? (
        <ul className="divide-y rounded-lg border">
          {jobs.map((j) => (
            <Row key={j.number} job={j} now={now} />
          ))}
        </ul>
      ) : (
        <p className="text-sm text-muted-foreground">
          Nothing runs or waits now.
        </p>
      )}
    </section>
  )
}
