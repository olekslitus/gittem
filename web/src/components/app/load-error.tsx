import { RotateCwIcon, TriangleAlertIcon } from "lucide-react"

import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

/** Where data would be when its request failed: an empty state would say there is none. */
export function LoadError({
  what,
  error,
  onRetry,
  className,
}: {
  what: string
  error: string
  onRetry?: () => void
  className?: string
}) {
  return (
    <div
      role="alert"
      data-slot="load-error"
      className={cn(
        "flex flex-wrap items-center gap-x-2 gap-y-1 rounded-xl border border-warning/30 bg-warning/5 px-3 py-2.5 text-ui",
        className
      )}
    >
      <TriangleAlertIcon className="size-4 shrink-0 text-warning" />
      <span className="min-w-0">
        Couldn't load {what}: {error}
      </span>
      {onRetry && (
        <Button size="xs" variant="outline" onClick={onRetry}>
          <RotateCwIcon /> Retry
        </Button>
      )}
    </div>
  )
}
