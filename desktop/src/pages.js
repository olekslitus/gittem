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
body{margin:0;height:100vh;display:grid;place-items:center;font:14px/1.5 -apple-system,system-ui,sans-serif;background:transparent;color:#ddd;-webkit-app-region:drag;user-select:none;cursor:default}
main{box-sizing:border-box;width:min(560px,90vw);padding:28px;border-radius:14px;background:#1a1a1a;border:1px solid #ffffff1a}
h1{font-size:16px;font-weight:600;margin:0 0 8px}p{margin:0;color:#aaa;user-select:text;overflow-wrap:anywhere}
pre{display:flex;flex-direction:column-reverse;margin:14px 0 0;padding:10px 12px;max-height:180px;overflow:auto;border-radius:8px;background:#111;color:#aaa;font:12px/1.5 ui-monospace,monospace;white-space:pre-wrap;overflow-wrap:anywhere;user-select:text;-webkit-app-region:no-drag}
nav{display:flex;flex-wrap:wrap;gap:8px;margin-top:18px}
a{padding:6px 12px;border-radius:8px;border:1px solid #ffffff26;color:#ddd;text-decoration:none;cursor:default;-webkit-app-region:no-drag;-webkit-user-drag:none}
a:hover{background:#ffffff14}a.main{background:#eee;border-color:#eee;color:#111}a.main:hover{background:#fff}
</style></head><body><main><h1>${esc(title)}</h1><p>${esc(text)}</p>${details ? `<pre><span>${esc(details)}</span></pre>` : ""}${
    buttons.length ? `<nav>${buttons.join("")}</nav>` : ""
  }</main></body></html>`;
}

const url = (p) => "data:text/html;charset=utf-8," + encodeURIComponent(page(p));

/** The action a link of these pages names, or null. */
const action = (link) => (link.startsWith(SCHEME) ? link.slice(SCHEME.length) : null);

module.exports = { SCHEME, action, page, url };
