// Draws the pictures of gittem.com that come from its logo, font and words: site/og.png, the
// 1200 x 630 card shown when a link is shared, and the icons browsers and phones ask for as PNG.
//
//   node scripts/site/media/card.mjs        (once: cd perf && pnpm install)
import { readFileSync } from "node:fs"
import { createRequire } from "node:module"
import { dirname, resolve } from "node:path"
import { fileURLToPath } from "node:url"

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../../..")
const { chromium } = createRequire(resolve(root, "perf/package.json"))("@playwright/test")
const site = (file) => resolve(root, "site", file)

const landing = readFileSync(site("index.html"), "utf8")
const logo = readFileSync(resolve(root, "scripts/site/media/logo-large.svg"), "utf8")
const title = landing.match(/<h1>([^<]+)<\/h1>/)[1]
const font = readFileSync(site("fonts/geist.woff2")).toString("base64")
const favicon = readFileSync(site("favicon.svg")).toString("base64")
const icon = readFileSync(resolve(root, "scripts/site/media/icon.svg")).toString("base64")

const card = `<!doctype html><style>
@font-face { font-family: Geist; src: url(data:font/woff2;base64,${font}) format("woff2"); font-weight: 100 900; }
* { box-sizing: border-box; margin: 0; }
body { width: 1200px; height: 630px; padding: 72px 80px; display: flex; flex-direction: column; justify-content: space-between;
  background: #ffffff; color: #161615; font-family: Geist; }
svg { height: 72px; width: auto; align-self: flex-start; }
h1 { max-width: 960px; font-weight: 600; font-size: 116px; line-height: 1; letter-spacing: -0.045em; text-wrap: balance; }
p { font-size: 32px; color: #6a6a67; }
</style>${logo}<h1>${title}</h1><p>gittem tells each agent, while it works</p>`

const browser = await chromium.launch({ channel: "chrome" })
const shot = async (html, width, height, file, more = {}) => {
  const page = await browser.newPage({ viewport: { width, height } })
  await page.setContent(html)
  await page.evaluate(() => Promise.all([document.fonts.ready, ...[...document.images].map((i) => i.decode())]))
  await page.screenshot({ path: site(file), ...more })
  await page.close()
  console.log(`wrote site/${file}`)
}
await shot(card, 1200, 630, "og.png")
const image = (file, size) => `<style>body { margin: 0 } img { display: block }</style><img width="${size}" height="${size}" src="data:image/svg+xml;base64,${file}">`
await shot(image(favicon, 32), 32, 32, "favicon-32.png", { omitBackground: true })
await shot(image(icon, 180), 180, 180, "apple-touch-icon.png")
await browser.close()
