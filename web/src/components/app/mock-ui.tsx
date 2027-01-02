import {
  Loader2Icon,
  CheckCircle2Icon,
  CircleDashedIcon,
  MinusCircleIcon,
  XCircleIcon,
} from "lucide-react"

import type { CheckStatus, Risk } from "@/mock/intents"
import { cn } from "@/lib/utils"
import { Badge } from "@/components/ui/badge"

export function CheckIcon({
  status,
  className,
}: {
  status: CheckStatus
  className?: string
}) {
  const m = {
    pass: [CheckCircle2Icon, "text-success"],
    fail: [XCircleIcon, "text-destructive"],
    running: [Loader2Icon, "text-foreground animate-spin"],
    pending: [CircleDashedIcon, "text-muted-foreground"],
    waived: [MinusCircleIcon, "text-muted-foreground"],
  } as const
  const [Icon, cls] = m[status]
  return <Icon className={cn("size-4 shrink-0", cls, className)} />
}

export function RiskBadge({ risk, zone }: { risk: Risk; zone?: string }) {
  const variant = {
    low: "success",
    medium: "warning",
    high: "destructive",
  } as const
  return (
    <Badge variant={variant[risk]}>
      {risk} risk{zone && <span>· {zone}</span>}
    </Badge>
  )
}

export function Avatar({
  name,
  agent,
  className,
}: {
  name: string
  agent?: boolean
  className?: string
}) {
  const initials = name
    .split(/[-\s]/)
    .map((p) => p[0])
    .join("")
    .slice(0, 2)
    .toUpperCase()
  return (
    <span
      title={name}
      className={cn(
        "inline-flex size-6 shrink-0 items-center justify-center rounded-full text-2xs font-semibold",
        agent
          ? "rounded-md bg-foreground/10 text-foreground"
          : "bg-muted text-foreground",
        className
      )}
    >
      {initials}
    </span>
  )
}

export function Pill({
  children,
  className,
}: {
  children: React.ReactNode
  className?: string
}) {
  return (
    <Badge variant="secondary" className={className}>
      {children}
    </Badge>
  )
}
