import { Toggle } from "@base-ui/react/toggle"
import { ToggleGroup } from "@base-ui/react/toggle-group"

import { cn } from "@/lib/utils"

export interface SegmentedOption<T extends string> {
  value: T
  label?: React.ReactNode
  /** How many there are, after the label. */
  count?: number
  /** For a label that is only an icon. */
  title?: string
}

/**
 * One choice of a few, shown side by side: a filter, or a setting. It looks like `Tabs`; use those
 * when the choice opens another part of the page. Arrow keys move between the options.
 */
function Segmented<T extends string>({
  value,
  options,
  onChange,
  disabled,
  className,
  ...props
}: {
  value: T
  options: readonly (T | SegmentedOption<T>)[]
  onChange: (value: T) => void
  disabled?: boolean
  className?: string
  "aria-label"?: string
  "aria-labelledby"?: string
}) {
  return (
    <ToggleGroup
      data-slot="segmented"
      value={[value]}
      // Pressing the chosen one again keeps it: there is always one.
      onValueChange={(v) => v[0] && onChange(v[0])}
      disabled={disabled}
      className={cn(
        "flex min-h-8 w-fit max-w-full flex-wrap items-center rounded-lg bg-muted p-[3px]",
        className
      )}
      {...props}
    >
      {options.map((o) => {
        const x: SegmentedOption<T> = typeof o === "string" ? { value: o } : o
        return (
          <Toggle
            key={x.value}
            value={x.value}
            title={x.title}
            aria-label={x.title}
            className="inline-flex h-[26px] flex-auto items-center justify-center gap-1.5 rounded-[7px] border border-transparent px-2 text-ui font-medium whitespace-nowrap text-muted-foreground transition-colors outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 disabled:opacity-50 data-pressed:bg-background data-pressed:text-foreground dark:data-pressed:border-input dark:data-pressed:bg-input/30 [&_svg]:size-4"
          >
            {x.label ?? x.value}
            {x.count !== undefined && (
              <span className="text-2xs tabular-nums">
                {x.count.toLocaleString()}
              </span>
            )}
          </Toggle>
        )
      })}
    </ToggleGroup>
  )
}

export { Segmented }
