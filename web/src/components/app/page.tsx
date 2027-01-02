import type { LucideIcon } from "lucide-react"
import type { ReactNode } from "react"

import { Link } from "react-router"
import { ArrowUpRightIcon, BookOpenIcon } from "lucide-react"

import { Spinner } from "@/components/ui/spinner"
import { docsUrl } from "@/nav"

import { cn } from "@/lib/utils"

export function Page({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <div
      className={cn(
        "mx-auto flex w-full max-w-[1440px] flex-col gap-7 p-5 lg:px-8 lg:py-7",
        className
      )}
    >
      {children}
    </div>
  )
}

/** Page title row. Titles stay plain and the page itself explains what it holds; `meta` is for
 * how much data it shows and how old that is. */
export function PageHeader({
  title,
  badge,
  meta,
  actions,
}: {
  title: string
  meta?: ReactNode
  badge?: ReactNode
  actions?: ReactNode
}) {
  return (
    <div
      data-slot="page-header"
      data-drag
      className="flex min-h-9 flex-wrap items-center justify-between gap-x-4 gap-y-2"
    >
      <div className="flex min-w-0 items-center gap-2.5">
        <h1 className="truncate gm-title">{title}</h1>
        {badge}
        {meta && (
          <div className="min-w-0 truncate text-xs text-muted-foreground">
            {meta}
          </div>
        )}
      </div>
      {actions && (
        <div className="flex flex-wrap items-center gap-2">{actions}</div>
      )}
    </div>
  )
}

export function SectionTitle({
  children,
  right,
  className,
}: {
  children: ReactNode
  right?: ReactNode
  className?: string
}) {
  return (
    <div className={cn("flex items-center justify-between gap-2", className)}>
      <h2 className="gm-label">{children}</h2>
      {right}
    </div>
  )
}

/** A page's numbers, as one strip. Its children are `Stat`s. Give it `lg:grid-cols-` with their number:
 * below that width they stand in two columns. */
export function Stats({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <div
      data-slot="stats"
      className={cn(
        "grid grid-cols-2 gap-px overflow-hidden rounded-xl border bg-border bg-clip-padding shadow-card *:last:odd:max-lg:col-span-2",
        className
      )}
    >
      {children}
    </div>
  )
}

export function Stat({
  label,
  value,
  hint,
  icon: Icon,
  tone,
}: {
  label: string
  value: ReactNode
  hint?: ReactNode
  icon?: LucideIcon
  tone?: "default" | "success" | "warning" | "destructive" | "primary"
}) {
  const toneCls = {
    default: "text-muted-foreground",
    success: "text-success",
    warning: "text-warning",
    destructive: "text-destructive",
    primary: "text-foreground",
  }[tone ?? "default"]
  return (
    <div
      data-slot="stat"
      className="flex flex-col gap-1 rounded-xl border bg-card p-4 shadow-card in-data-[slot=stats]:rounded-none in-data-[slot=stats]:border-0 in-data-[slot=stats]:shadow-none"
    >
      <div className="flex items-center justify-between text-xs font-medium text-muted-foreground">
        {label}
        {Icon && <Icon className={cn("size-3.5", toneCls)} />}
      </div>
      <div className="text-2xl font-semibold tracking-tight tabular-nums">
        {value}
      </div>
      {hint && <div className="text-xs text-muted-foreground">{hint}</div>}
    </div>
  )
}

export function Mono({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <span className={cn("font-mono text-[0.92em]", className)}>{children}</span>
  )
}

export function EmptyState({
  icon: Icon,
  title,
  children,
}: {
  icon: LucideIcon
  title: string
  children?: ReactNode
}) {
  return (
    <div
      data-slot="empty-state"
      className="flex flex-col items-center justify-center gap-2 rounded-xl border border-dashed px-6 py-12 text-center"
    >
      <Icon className="size-5 text-muted-foreground" />
      <div className="text-sm font-medium">{title}</div>
      {children && (
        <div className="max-w-md text-ui text-pretty text-muted-foreground">
          {children}
        </div>
      )}
    </div>
  )
}

/** While a page or a part of it is being read. It waits a moment before it shows, so a quick answer
 * doesn't flash a spinner first. */
export function LoadingState({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <div
      role="status"
      data-slot="loading-state"
      className={cn(
        "flex gm-late items-center gap-2 text-ui text-muted-foreground",
        className
      )}
    >
      <Spinner />
      {children}
    </div>
  )
}

/** A quiet link to a related page, for header actions: "see also" without a subtitle. */
export function RelatedLink({
  to,
  children,
}: {
  to: string
  children: ReactNode
}) {
  return (
    <Link
      to={to}
      className="inline-flex h-8 items-center gap-1 rounded-md px-2 text-ui text-muted-foreground outline-hidden hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
    >
      {children}
      <ArrowUpRightIcon className="size-3.5" />
    </Link>
  )
}

/** A header link to the docs page that explains this one (instead of explaining it inline). */
export function DocsLink({
  path,
  children,
}: {
  path: string
  children: ReactNode
}) {
  return (
    <a
      href={docsUrl(path)}
      target="_blank"
      rel="noreferrer"
      className="inline-flex h-8 items-center gap-1.5 rounded-md px-2 text-ui text-muted-foreground outline-hidden hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
    >
      <BookOpenIcon className="size-3.5" />
      {children}
      <ArrowUpRightIcon className="size-3.5" />
    </a>
  )
}
