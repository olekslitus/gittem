import { Loader2Icon } from "lucide-react"
import { cn } from "@/lib/utils"

/** Something is running. One size in text and buttons; a button's own `size-*` rule still applies. */
function Spinner({ className }: { className?: string }) {
  return (
    <Loader2Icon
      data-slot="spinner"
      aria-hidden
      className={cn("size-4 shrink-0 animate-spin", className)}
    />
  )
}

export { Spinner }
