import { mergeProps } from "@base-ui/react/merge-props"
import { useRender } from "@base-ui/react/use-render"
import { cn } from "@/lib/utils"

/** Rows in one card, with a hairline between them. Tab goes from row to row; a page that wants the
 * arrow keys or j and k adds them itself, as the inbox does. */
function List({ className, ...props }: React.ComponentProps<"ul">) {
  return (
    <ul
      data-slot="list"
      className={cn(
        "flex flex-col divide-y overflow-hidden rounded-xl border bg-card shadow-card",
        className
      )}
      {...props}
    />
  )
}

/** One row of a `List`. */
function ListRow({ className, ...props }: React.ComponentProps<"li">) {
  return (
    <li
      data-slot="list-row"
      className={cn("min-w-0 px-4 py-3 text-ui", className)}
      {...props}
    />
  )
}

/**
 * What fills a row you can press, as a link or a button: `<ListRowAction render={<Link to="…" />}>`.
 * Put it in a `ListRow` with `p-0`. Its focus ring is drawn inside, because the list clips it.
 */
function ListRowAction({
  className,
  render,
  ...props
}: useRender.ComponentProps<"button">) {
  return useRender({
    defaultTagName: "button",
    props: mergeProps<"button">(
      {
        className: cn(
          "flex w-full min-w-0 items-center gap-3 px-4 py-3 text-left text-ui outline-hidden transition-colors hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-inset active:bg-accent aria-current:bg-accent aria-selected:bg-accent aria-[current=page]:bg-accent forced-colors:focus-visible:-outline-offset-3",
          className
        ),
      },
      props
    ),
    render,
    state: { slot: "list-row-action" },
  })
}

export { List, ListRow, ListRowAction }
