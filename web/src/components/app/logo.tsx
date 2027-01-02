import { cn } from "@/lib/utils"
import { MARKS, WORD } from "./logo-paths"

const markFor = (px: number) =>
  MARKS.find((m) => px >= m.from) ?? MARKS[MARKS.length - 1]

/** Two halves of work round one hub. It picks the drawing for its size in pixels and for the theme:
 * small and light ones have more space in them, so that all of them look the same. */
export function Mark({
  size,
  className,
}: {
  size: number
  className?: string
}) {
  const m = markFor(size)
  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      className={cn("shrink-0 text-foreground", className)}
      aria-hidden
    >
      <path className="dark:hidden" fill="currentColor" d={m.onLight} />
      <path className="not-dark:hidden" fill="currentColor" d={m.onDark} />
    </svg>
  )
}

/** The mark with the name beside it, for 20 to 32 px: `size` is the mark's height. Larger ones are in
 * brand/. `decorative` inside a link that has a name of its own. */
export function Logo({
  size = 24,
  decorative,
  className,
}: {
  size?: number
  decorative?: boolean
  className?: string
}) {
  const m = markFor(size)
  return (
    <svg
      viewBox={`0 -2 ${WORD.width} 28`}
      width={(size * WORD.width) / 24}
      height={(size * 28) / 24}
      className={cn("shrink-0 text-foreground", className)}
      {...(decorative
        ? { "aria-hidden": true }
        : { role: "img", "aria-label": "gittem" })}
      fill="currentColor"
    >
      <g className="dark:hidden">
        <path d={m.onLight} />
        <path {...WORD.onLight} />
      </g>
      <g className="not-dark:hidden">
        <path d={m.onDark} />
        <path {...WORD.onDark} />
      </g>
    </svg>
  )
}
