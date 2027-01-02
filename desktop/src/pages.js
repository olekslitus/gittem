// The app's own pages, for when there is no hub to show. Their links are `gittem-app:<action>`;
// main.js runs the action when one is pressed on these pages, and nowhere else.

const SCHEME = "gittem-app:";

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

/** `actions` are [action, label] pairs; the first is the main one. `details` is shown as a log is. */
function page({ title, text, details, actions = [] }) {
  const buttons = actions.map(([a, label], i) => `<a class="${i ? "" : "main"}" href="${SCHEME}${a}">${esc(label)}</a>`);
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>gittem</title>
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<meta name="color-scheme" content="dark"><style>
body{margin:0;height:100vh;display:grid;place-items:center;font:13px/1.55 -apple-system,system-ui,sans-serif;background:transparent;color:#f0f0ee;-webkit-app-region:drag;user-select:none;cursor:default}
main{box-sizing:border-box;width:min(520px,90vw);padding:28px;border-radius:16px;background:#161615;border:1px solid #ffffff14}
h1{font-size:16px;font-weight:600;letter-spacing:-.01em;margin:0 0 6px}p{margin:0;color:#b0b0ac;user-select:text;overflow-wrap:anywhere}
pre{display:flex;flex-direction:column-reverse;margin:16px 0 0;padding:10px 12px;max-height:180px;overflow:auto;border-radius:10px;background:#0d0d0c;color:#b0b0ac;font:12px/1.55 ui-monospace,monospace;white-space:pre-wrap;overflow-wrap:anywhere;user-select:text;-webkit-app-region:no-drag}
nav{display:flex;flex-wrap:wrap;gap:8px;margin-top:20px}
a{box-sizing:border-box;height:32px;padding:0 12px;border-radius:10px;border:1px solid #ffffff21;color:#f0f0ee;font-weight:500;line-height:30px;text-decoration:none;cursor:default;transition:background-color .12s;-webkit-app-region:no-drag;-webkit-user-drag:none}
a:hover{background:#ffffff14}a:active{background:#ffffff1f}a:focus-visible{outline:3px solid #ffffff59}a.main{background:#f2f2f0;border-color:#f2f2f0;color:#161615}a.main:hover{background:#d9d9d7}
</style></head><body><main><h1>${esc(title)}</h1><p>${esc(text)}</p>${details ? `<pre><span>${esc(details)}</span></pre>` : ""}${
    buttons.length ? `<nav>${buttons.join("")}</nav>` : ""
  }</main></body></html>`;
}

const url = (p) => "data:text/html;charset=utf-8," + encodeURIComponent(page(p));

/** The action a link of these pages names, or null. */
const action = (link) => (link.startsWith(SCHEME) ? link.slice(SCHEME.length) : null);

module.exports = { SCHEME, action, page, url };
