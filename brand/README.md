# gittem brand

The logo is a mark, two halves around one hub, with the name "gittem" beside it in Open Runde Bold.

| File | Use |
|---|---|
| `logo-black.svg`, `logo-white.svg` | The mark and the name, from 64 px high, for light and dark backgrounds |
| `logo-small-black.svg`, `logo-small-white.svg` | The same for 20 to 32 px, as in a header: more space in it |
| `mark/large-*.svg` | The mark alone, from 64 px |
| `mark/medium-*.svg` | 28 to 63 px |
| `mark/small-*.svg` | 18 to 27 px |
| `mark/tiny-*.svg` | Under 18 px |
| `favicon.svg` | The tiny mark, black or white after the browser's theme |
| `icon.svg` | The app icon: macOS, Linux launchers, windows |
| `icon-small.svg` | The app icon for 16 to 32 px, for packages that take one file per size |
| `glyph.svg` | The macOS menu bar icon, in `currentColor` |
| `icons/*.svg`, `fonts/Jersey25-Regular.ttf` | The pixel icons and the typeface of the earlier look, which gittem.com still uses |

Black and white are different drawings, and so are the sizes: see "The logo" in [LANGUAGE.md](LANGUAGE.md). Colours: black `#161615`, white `#fafaf9`, and greys. No accent colour.

Everything is an outline, so it looks the same everywhere without loading a font. [Open Runde](https://github.com/lauridskern/open-runde) is made from Inter and is under the SIL Open Font License 1.1, which allows its use in a logo. The interface is set in Geist, not in Open Runde.

After a change to `icon.svg` or `glyph.svg`, run `pnpm icons` in `desktop/` and commit the PNGs it writes. The web app keeps its own copies: `web/public/favicon.svg`, `favicon-32.png`, `apple-touch-icon.png`, and the outlines in `web/src/components/app/logo-paths.ts`.

The design language (colour, type, shape, components, motion) is in [LANGUAGE.md](LANGUAGE.md).
