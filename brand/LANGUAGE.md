# gittem design language

Clear: black, white and grey, one typeface, thin lines, rounded corners. The interface is quiet so that the work in it stands out. The app (`web/`) is the reference; its tokens are in [`web/src/index.css`](../web/src/index.css), and [DESIGN.md](../DESIGN.md) lists them with the components.

gittem.com still has the earlier look, square and with a pixel typeface, until it moves to this one.

## 1. Principles

1. **Quiet by default.** The frame, the sidebar and the lines recede. Text, and the one thing that is selected, carry the contrast.
2. **The same thing looks the same everywhere.** One card, one row, one badge, one empty state, one way to wait. If a page needs something else, the component changes, not the page.
3. **It answers at once.** Every press shows a change within 100 ms. Waiting is shown in the place that waits, and only once it lasts.
4. **Few words, real numbers.** Short lines. Explanations live in the docs, one link away.
5. **Everything works from the keyboard,** and the key is printed where it helps.

## 2. Colour

Black, white and grey, a touch warm. There is no accent colour: emphasis comes from contrast, weight and place. Hue means state and nothing else:

| Token | Means |
|---|---|
| `destructive` | It failed, or it destroys something |
| `warning` | It needs a look |
| `success` | It passed, or it is running well |
| `merged` | A merged pull request |
| `--lang-*` | A programming language, at low chroma |

- Text has a contrast of at least 4.5 to 1 in both themes, `muted-foreground` included. Don't make text fainter with an opacity.
- A state's tint is its colour at 10%, and 15% on hover. More than that, and its text no longer reaches the contrast.
- No literal colours and no palette classes such as `text-red-600`: a token, or a new token. `gm check` refuses the rest.

## 3. Type

**Geist** for everything, **Geist Mono** for code, paths, branches in code and commands. Both are local files.

| Class | Size | For |
|---|---|---|
| `gm-title` | 20 px, semibold | The page's title, once |
| `text-sm` | 14 px | Card titles, form text, what you read |
| `text-ui` | 13 px | Rows, buttons, tabs, the sidebar |
| `text-xs` | 12 px | Details under a row, labels over a group (`gm-label`) |
| `text-2xs` | 11 px | Badges, keys, counts |

Numbers on the page's strip are 24 px. There are no other sizes. Labels are in sentence case, never in capitals.

## 4. Shape

Corners get smaller from the outside in, so that a thing inside another follows its curve.

| | Radius |
|---|---|
| The panel a page sits in | 16 px |
| Dialogs (`rounded-2xl`) | 18 px |
| Cards and lists (`rounded-xl`) | 14 px |
| Buttons, fields, tabs (`rounded-lg`) | 10 px, and 8 px for the small ones |
| Rows in a menu (`rounded-md`), badges (`rounded-sm`) | 8 and 6 px |
| Dots, avatars, switches | round |

- **Lines** are 1 px in `--border`. A card has a line, and a shadow you hardly see. What lies inside a card has neither: it gets a fill, or a line, not both.
- **Height** has three steps: on the page (`shadow-card`), the panel (`shadow-panel`), and what opens over both (`shadow-pop`).
- No box in a box. Inside a card, a line or a space separates.

## 5. Space

Multiples of 4 px. 28 px between the parts of a page, 16 px inside a card, 12 px above and below a row. The app is a tool people look at all day: a row is one or two lines, and a page shows its work without scrolling first.

## 6. Components

| For | Use | Not |
|---|---|---|
| Something to press | `Button`: 32 px, `sm` 28 px, `xs` 24 px | Another height |
| One main action of a page | `Button`, default | Two of them |
| Rows | `List`, `ListRow`, `ListRowAction` | A bordered `ul` |
| A page's numbers | `Stats` with `Stat` | Separate boxes |
| A word about state | `Badge`, with `success`, `warning` or `destructive` when it is a state | Coloured text in a box |
| Nothing there | `EmptyState`: an icon, what is missing, what to do | A line of grey text |
| Waiting for data | `LoadingState`; `Spinner` in a button | A spinner that flashes |
| It failed | `LoadError`, with Retry | An empty state |
| Something to know or decide | `Alert`, with `warning`, `success` or `destructive` | A tinted box |

## 7. Icons

Lucide, 16 px in rows and buttons, 12 px in badges, in the colour of the text beside them. An icon helps to find a thing again; where the word says it, leave the icon out.

## 8. Motion

- 120 ms, ease-out, for colour and small moves. Dialogs and menus take 100 ms.
- Nothing moves on its own, except what shows that something runs.
- `prefers-reduced-motion` ends all of it, except spinners: they turn slowly, because a still one looks stuck.

## 9. Focus and keys

- Focus is a 3 px ring in `--ring`, on everything you can reach with Tab. In a list it is drawn inside the row.
- Hover lightens or darkens the fill. Press goes one step further. Neither moves what is around it.
- Tab reaches every row of a list. Where people work through a list, as in the inbox, `j` and `k` move too. Escape closes what is on top and gives the focus back.

## 10. The logo

Two halves of work around one hub, with a gap that never closes: agents beside each other, and gittem in the middle. The files are listed in [README.md](README.md).

The name is set in Open Runde Bold. Use it for the logo only; everything else is Geist.

**The space grows as the logo shrinks, and in white.** Small gaps fill in, and light shapes look larger than dark ones, so one drawing can't look the same everywhere. This goes for the gaps in the mark, the space between the letters, and the space between the two. There are four sizes, each in black and in white:

| Drawing | The mark is |
|---|---|
| `large` | 64 px and more |
| `medium` | 28 to 63 px |
| `small` | 18 to 27 px |
| `tiny` | under 18 px |

- In the app, `<Mark size={…}>` and `<Logo size={…}>` pick the drawing by size and theme. Don't scale them with a class.
- Use 16, 24 or 48 px where you can: the hub then falls on whole pixels.
- One colour: `#161615` on light, `#fafaf9` on dark.
- Leave a quarter of its height free around it. Don't turn it, outline it or put it in a circle.
