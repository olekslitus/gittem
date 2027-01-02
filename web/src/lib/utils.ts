import { createCn } from "cn/config"

/** Joins class names; the last of two that clash wins. It knows the sizes and shadows of index.css:
 * without them it takes `text-ui` for a colour and drops the real one. */
export const cn = createCn({
  extend: {
    theme: { text: ["2xs", "ui"], shadow: ["card", "panel", "pop"] },
  },
})
