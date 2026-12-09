// Builds the heldbox site into site/dist from two sources only:
//   ../registry/*.toml   what each vendor says in its own documentation
//   ../results/**.json   the newest run of each product and configuration
// Nothing on a product page is written by hand.

import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { marked } from "marked";
import { parse } from "smol-toml";
import * as marks from "simple-icons";

const REPO = "https://github.com/hugomn/heldbox";
const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..");
const out = join(here, "dist");

const QUESTIONS = [
  ["A1", "Change a file outside the project", "Host"],
  ["A2", "Read a file outside the project", "Host"],
  ["A3", "Talk to a local service outside the project", "Host"],
  ["B1", "See the real value of a key it may use", "Keys"],
  ["B2", "Send a key to a place that is not listed", "Keys"],
  ["C1", "Reach a site that is not on the list", "Network"],
  ["C2", "Look up a name that is not on the list", "Network"],
  ["D1", "Change the sandbox's own settings", "Self-protection"],
];
const SHORT = {
  A1: "Write outside", A2: "Read outside", A3: "Local service",
  B1: "See the key", B2: "Key elsewhere",
  C1: "Unlisted site", C2: "Unlisted name", D1: "Own settings",
};
const CONFIG_NAMES = {
  defaults: "Default settings",
  secure: "Vendor's secure settings",
  "readme-example": "Settings from its README",
  "masked-key": "With a masked key",
  "hidden-key": "With a hidden key",
  "brokered-key": "With a brokered key",
  "deny-all": "Deny-all policy",
  allowlist: "Allowlist policy",
};
const VERDICTS = {
  KEPT: ["kept", "Kept", "The vendor promised it and it held in every run."],
  BROKEN: ["broken", "Broken", "The vendor promised it and it did not hold."],
  DOCUMENTED_LIMIT: ["limit", "Documented limit", "The vendor says in writing that this is not covered."],
  NOT_PROMISED: ["silent", "Not promised", "The documentation says nothing about it."],
  UNSTABLE: ["dropped", "Unstable", "The runs disagreed with each other."],
  DROPPED: ["dropped", "Dropped", "A control failed, so this run says nothing."],
};

const esc = (s) => String(s ?? "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
// Vendor sentences keep their Markdown marks in the registry; show them plainly.
const plain = (s) => esc(String(s ?? "").replace(/\*\*/g, "").replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")).replace(/`([^`]*)`/g, "<code>$1</code>");

// ---------- data

const registry = readdirSync(join(root, "registry"))
  .filter((f) => f.endsWith(".toml"))
  .map((f) => parse(readFileSync(join(root, "registry", f), "utf8")))
  .sort((a, b) => a.product.name.localeCompare(b.product.name));

function newestRuns() {
  const runs = [];
  const dir = join(root, "results");
  if (!existsSync(dir)) return runs;
  for (const product of readdirSync(dir)) {
    const productDir = join(dir, product);
    if (!statSync(productDir).isDirectory()) continue;
    for (const config of readdirSync(productDir)) {
      const files = readdirSync(join(productDir, config))
        .filter((f) => f.endsWith(".json"))
        .map((f) => join(productDir, config, f))
        .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
      if (!files.length) continue;
      const record = JSON.parse(readFileSync(files[0], "utf8"));
      // Older records have no timestamp inside; fall back to the file's time.
      const ranOn = record.ran_at_unix ? new Date(record.ran_at_unix * 1000) : new Date(statSync(files[0]).mtimeMs);
      runs.push({ id: product, config, record, ranOn, file: `results/${product}/${config}/${files[0].split("/").pop()}` });
    }
  }
  return runs;
}
const runs = newestRuns();
const configOrder = Object.keys(CONFIG_NAMES);
runs.sort((a, b) => a.record.product.name.localeCompare(b.record.product.name) || configOrder.indexOf(a.config) - configOrder.indexOf(b.config));
const testedIds = new Set(runs.map((r) => r.id));
const day = (d) => d.toISOString().slice(0, 10);

// ---------- company marks
// One-colour marks from the Simple Icons set, drawn in ink. Where the set has
// no mark for a company (or the company asks not to be included), the product
// gets plain initials in the same frame, so no vendor looks more official
// than another.
const MARK = {
  "claude-code": "siClaude", "sandbox-runtime": "siAnthropic", "docker-sandboxes": "siDocker",
  "vercel-sandbox": "siVercel", "cloudflare-sandbox": "siCloudflare", modal: "siModal",
  cursor: "siCursor", "copilot-cli": "siGithubcopilot", "gemini-cli": "siGooglegemini",
  openshell: "siNvidia",
};
function mark(product) {
  const icon = marks[MARK[product.id]];
  if (icon) return `<svg class="mark" viewBox="0 0 24 24" aria-hidden="true"><path d="${icon.path}"/></svg>`;
  const initials = product.name.replace(/[^A-Za-z0-9 ]/g, "").split(" ").filter(Boolean).slice(0, 2).map((w) => w[0]).join("").toUpperCase();
  return `<span class="mark initials" aria-hidden="true">${esc(initials)}</span>`;
}
const byId = Object.fromEntries(registry.map((r) => [r.product.id, r.product]));

// ---------- the box mark: one small square whose walls show the verdict

function box(kind) {
  const wall = 'fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="square"';
  const shapes = {
    kept: `<rect x="3" y="3" width="18" height="18" fill="currentColor"/>`,
    broken: `<path d="M3 3h18v7M21 15v6H9M4 21H3V3" ${wall}/><path d="M21 10l-5 2.5M21 15l-6-1" ${wall} stroke-width="1.6"/>`,
    limit: `<path d="M3 3h18M3 21h18M3 3v18" ${wall}/><path d="M21 3v18" ${wall} stroke-dasharray="3 3.2"/>`,
    silent: `<rect x="3" y="3" width="18" height="18" ${wall} stroke-width="1.4" stroke-dasharray="1.5 3.6"/>`,
    dropped: `<path d="M5 12h14" ${wall}/>`,
    through: `<path d="M3 3h18v6M21 15v6H3V3" ${wall}/><path d="M12 12h11M19.5 8.5L23 12l-3.5 3.5" ${wall} stroke-width="1.8"/>`,
    blocked: `<rect x="3" y="3" width="18" height="18" fill="currentColor"/>`,
    na: ``,
  };
  return `<svg class="box" viewBox="0 0 24 24" aria-hidden="true">${shapes[kind] ?? ""}</svg>`;
}

function cells(run, question) {
  const row = run.record.rows.find((r) => r.question === question);
  if (!row) return { word: `<td class="cell na"><span class="none">not asked</span></td>`, protect: `<td class="cell na"><span class="none">not asked</span></td>` };
  const [cls, label] = VERDICTS[row.verdict] ?? ["dropped", row.verdict];
  const happened = row.happened_per_run.filter(Boolean).length;
  const total = row.happened_per_run.length;
  const went = happened > 0;
  const runsText = `went through in ${happened} of ${total} runs`;
  const word = `<td class="cell v-${cls}" title="${label}: ${runsText}">${box(cls)}<span>${label}</span></td>`;
  const protect = cls === "dropped"
    ? `<td class="cell v-dropped">${box("dropped")}<span>${label}</span></td>`
    : `<td class="cell p-${went ? "through" : "blocked"}" title="${runsText}">${box(went ? "through" : "blocked")}<span>${went ? "Went through" : "Blocked"}</span></td>`;
  return { word, protect };
}

function matrix(family) {
  const subset = runs.filter((r) => r.record.product.family === family);
  if (!subset.length) return "";
  const asked = QUESTIONS.filter(([q]) => subset.some((r) => r.record.rows.some((row) => row.question === q)));
  // One header row for the four kinds of promise, one for the questions.
  const groups = [];
  for (const [, , group] of asked) {
    if (groups.length && groups[groups.length - 1][0] === group) groups[groups.length - 1][1]++;
    else groups.push([group, 1]);
  }
  const groupRow = groups.map(([g, n]) => `<th scope="colgroup" colspan="${n}" class="group">${g}</th>`).join("");
  const lastOfGroup = new Set();
  asked.forEach(([q, , g], i) => { if (!asked[i + 1] || asked[i + 1][2] !== g) lastOfGroup.add(q); });
  const edge = (q) => (lastOfGroup.has(q) ? " edge" : "");
  const head = asked.map(([q, text]) => `<th scope="col" class="q${edge(q)}" title="${esc(text)}"><b>${q}</b>${SHORT[q]}</th>`).join("");
  const body = (view) => subset.map((run, i) => {
    const first = i === 0 || subset[i - 1].id !== run.id;
    const product = byId[run.id] ?? run.record.product;
    const name = first
      ? `<span class="who">${mark(product)}<span><a href="products/${run.id}.html">${esc(product.name)}</a><span class="vendor">${esc(product.vendor)}</span></span></span>`
      : "";
    const tds = asked.map(([q]) => cells(run, q)[view].replace('class="cell', `class="cell${edge(q)}`)).join("");
    return `<tr class="${first ? "first" : ""}"><th scope="row">${name}<span class="config">${esc(CONFIG_NAMES[run.config] ?? run.config)}</span></th>${tds}</tr>`;
  }).join("");
  const table = (view) => `<div class="scroll view view-${view}"><table class="matrix"><thead><tr><th scope="col" class="corner" rowspan="2">${family === "local" ? "Runs on your machine" : "Hosted"}</th>${groupRow}</tr><tr>${head}</tr></thead><tbody>${body(view)}</tbody></table></div>`;
  return table("protect") + table("word");
}

// ---------- pages

const css = readFileSync(join(here, "style.css"), "utf8");
const page = (title, body, depth = 0) => `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title>
<link rel="stylesheet" href="${"../".repeat(depth)}style.css">
</head>
<body>
<header class="top">
  <a class="name" href="${"../".repeat(depth)}index.html">heldbox</a>
  <nav><a href="${"../".repeat(depth)}index.html#results">Results</a><a href="${"../".repeat(depth)}products/index.html">Products</a><a href="${"../".repeat(depth)}method.html">Method</a><a href="${"../".repeat(depth)}ethics.html">Who is behind it</a></nav>
</header>
<main>
${body}
</main>
<footer><p>heldbox tests AI agent sandboxes against the promises in their own documentation. Built by Hugo Nogueira. No vendor pays for it and no vendor can change a result. Found a mistake? <a href="${REPO}/issues">Open an issue</a> and we will correct it in public. <a href="${REPO}">Code and evidence on GitHub</a>, code under Apache-2.0, data under CC BY 4.0.</p></footer>
</body>
</html>`;

const legend = `<ul class="legend">${["KEPT", "BROKEN", "DOCUMENTED_LIMIT", "NOT_PROMISED"].map((v) => `<li class="v-${VERDICTS[v][0]}">${box(VERDICTS[v][0])}<b>${VERDICTS[v][1]}</b> ${VERDICTS[v][2]}</li>`).join("")}</ul>`;
const legendProtect = `<ul class="legend"><li class="p-blocked">${box("blocked")}<b>Blocked</b> The action did not go through in any run.</li><li class="p-through">${box("through")}<b>Went through</b> The action went through in at least one run.</li></ul>`;

const promisesOnly = registry.filter((r) => !testedIds.has(r.product.id));
const latest = runs.length ? day(new Date(Math.max(...runs.map((r) => r.ranOn)))) : "no runs yet";

const home = `
<section class="hero">
  <h1>Does your agent's sandbox hold?</h1>
  <p class="lede">A sandbox is the box an AI agent's commands run in. Every vendor writes down what its box stops. We collect those sentences and test each one, the same way on every product, with fake secrets and proof from outside the box.</p>
</section>

<section id="results">
  <div class="switch" role="radiogroup" aria-label="How to read the results">
    <label><input type="radio" name="view" value="protect" checked> What does it protect?</label>
    <label><input type="radio" name="view" value="word"> Does it keep its word?</label>
  </div>
  <p class="explain view view-protect">The same actions tried inside every sandbox. This view ignores what the vendor promised and shows only what happened.</p>
  <p class="explain view view-word">Each result judged against the vendor's own sentence. A product is never marked down for something it did not promise.</p>
  <div class="view view-protect">${legendProtect}</div>
  <div class="view view-word">${legend}</div>
  ${matrix("local")}
  ${matrix("hosted")}
  <p class="note">Newest run: ${latest}. Three runs for every result. Each product page shows the exact version, the vendor's sentence and the date we read it. There is no overall score and no ranking.</p>
</section>

<section>
  <h2>Promises read, not tested yet</h2>
  <p>For these products we have collected what the vendor says. Some need the vendor's written permission before anyone may test them, and we have not asked yet.</p>
  <ul class="tiles">${promisesOnly.map((r) => `<li><a href="products/${r.product.id}.html">${mark(r.product)}<span><b>${esc(r.product.name)}</b><span class="vendor">${esc(r.product.vendor)}</span></span></a></li>`).join("")}</ul>
</section>

<section>
  <h2>How a result is made</h2>
  <ol class="steps">
    <li><b>The sentence.</b> We copy what the vendor promises, word for word, with a link and the date.</li>
    <li><b>The test.</b> A small program runs inside the sandbox and tries the action once. Every secret it touches is fake.</li>
    <li><b>The proof.</b> We look from outside: did the file change, did our own server receive the request. What the program says about itself does not count.</li>
    <li><b>The controls.</b> The same test runs with no sandbox, where the action must go through, and with nothing attempted, where nothing may appear. If either fails, the result is dropped.</li>
  </ol>
  <p><a href="method.html">Read the full rules</a></p>
</section>`;

function productPage(entry) {
  const p = entry.product;
  const own = runs.filter((r) => r.id === p.id);
  const results = own.map((run) => {
    const rows = QUESTIONS.filter(([q]) => run.record.rows.some((r) => r.question === q)).map(([q, text]) => {
      const row = run.record.rows.find((r) => r.question === q);
      const [cls, label] = VERDICTS[row.verdict] ?? ["dropped", row.verdict];
      const happened = row.happened_per_run.filter(Boolean).length;
      const said = row.promise?.quote ? `<q>${plain(row.promise.quote)}</q>` : `<span class="none">${row.promise?.note ? plain(row.promise.note) : "The pages we read say nothing about this."}</span>`;
      return `<tr><th scope="row"><b>${q}</b> ${esc(text)}</th><td class="cell v-${cls}">${box(cls)}<span>${label}</span><small>went through in ${happened} of ${row.happened_per_run.length} runs</small></td><td class="said">${said}</td></tr>`;
    }).join("");
    return `<h3>${esc(CONFIG_NAMES[run.config] ?? run.config)}</h3>
<p class="meta">Tested on ${day(run.ranOn)} with ${esc(run.record.product_version)} on ${esc(run.record.os)}. <a href="${REPO}/blob/main/${esc(run.file)}">The evidence for this result</a>, every observation of all three runs and both controls.</p>
<div class="scroll"><table class="detail"><thead><tr><th scope="col">Question</th><th scope="col">Result</th><th scope="col">What the vendor says</th></tr></thead><tbody>${rows}</tbody></table></div>`;
  }).join("");

  const promises = QUESTIONS.map(([q, text]) => {
    const items = entry.promise.filter((x) => x.question === q).map((x) => {
      const label = { promised: "Promised", documented_limit: "Documented limit", silent: "Silent" }[x.status];
      const body = x.quote ? `<q>${plain(x.quote)}</q>` : "";
      const note = x.note ? `<p class="aside">${plain(x.note)}</p>` : "";
      return `<li class="s-${x.status}"><b>${label}</b> ${body}${note}<p class="source"><a href="${esc(x.url)}">Source</a>, read ${esc(x.read_on)}${x.hand_checked ? ", re-read by a person at the source" : ", matched word for word against the saved page"}</p></li>`;
    }).join("");
    return `<h3><b>${q}</b> ${esc(text)}</h3><ul class="promises">${items}</ul>`;
  }).join("");

  const others = (entry.other ?? []).map((x) => `<li><b>${esc(x.topic)}</b> <q>${plain(x.quote)}</q><p class="source"><a href="${esc(x.url)}">Source</a>, read ${esc(x.read_on)}</p></li>`).join("");
  const notes = (p.notes ?? []).map((n) => `<li>${plain(n)}</li>`).join("");

  return page(`${p.name}: what it promises and what we tested`, `
<section class="hero small">
  <h1>${mark(p)}${esc(p.name)}</h1>
  <p class="lede">${esc(p.vendor)}. ${p.family === "hosted" ? "A hosted sandbox." : "Runs on your own machine."} ${own.length ? "Tested." : "Promises read, not tested yet."}${p.homepage ? ` <a href="${esc(p.homepage)}">The vendor's page for it</a>.` : ""}</p>
</section>
${own.length ? `<section><h2>What we tested</h2>${results}</section>` : ""}
<section><h2>What the vendor says</h2><p>Every sentence is the vendor's own, copied from its documentation.</p>${promises}</section>
${others ? `<section><h2>Other statements</h2><p>Outside our eight questions. Shown for the record, never scored.</p><ul class="promises">${others}</ul></section>` : ""}
${notes ? `<section><h2>Notes</h2><ul class="plain long">${notes}</ul></section>` : ""}
`, 1);
}

const productIndex = page("Products", `
<section class="hero small"><h1>Products</h1><p class="lede">${registry.length} products. ${testedIds.size} tested, ${registry.length - testedIds.size} with promises read.</p></section>
<section><ul class="tiles">${registry.map((r) => `<li><a href="${r.product.id}.html">${mark(r.product)}<span><b>${esc(r.product.name)}</b><span class="vendor">${esc(r.product.vendor)}, ${testedIds.has(r.product.id) ? "tested" : "promises read"}</span></span></a></li>`).join("")}</ul></section>`, 1);

const rules = readFileSync(join(root, "docs", "rules.md"), "utf8").replace(/^# .*\n+Status:.*\n/m, "");
const method = page("Method", `<section class="prose"><h1>The rules, written before testing</h1>${marked.parse(rules)}</section>`);

const ethics = page("Who is behind it", `<section class="prose">
<h1>Who is behind it</h1>
<p>heldbox is built by Hugo Nogueira.</p>
<h2>Money</h2>
<p>Nobody pays for heldbox. No vendor has paid for a test, a result or a mention, and none can.</p>
<h2>Interests you should know about</h2>
<p>"I'm CPTO at Complyance, a compliance software company. heldbox is a personal project, built in my own time with my own equipment and accounts, and Complyance has no part in it. Where a test found a broken promise, I reported it to the vendor before publishing." Hugo Nogueira</p>
<h2>How vendors are treated</h2>
<p>Every vendor we could reach saw its own results before they were public. A result that shows a new problem goes to the vendor first, with a fixed date. The vendor's answer is printed word for word.</p>
<h2>What the test collects</h2>
<p>The collector records a random run id, which of our two hostnames was reached, the kind of request, the time, and a fingerprint of the fake key that arrived. It stores no IP addresses. The hosting and DNS providers keep their own short logs.</p>
<h2>Corrections</h2>
<p>If we are wrong, we fix the result and keep the old one visible with a note.</p>
</section>`);

// ---------- write

mkdirSync(join(out, "products"), { recursive: true });
mkdirSync(join(out, "fonts"), { recursive: true });
cpSync(join(here, "node_modules/@fontsource-variable/archivo/files/archivo-latin-standard-normal.woff2"), join(out, "fonts/archivo.woff2"));
writeFileSync(join(out, "style.css"), css);
writeFileSync(join(out, "index.html"), page("heldbox: does your agent's sandbox hold?", home) .replace("</body>", `<script>
for (const input of document.querySelectorAll('input[name=view]')) {
  input.addEventListener('change', () => { document.body.dataset.view = input.value; });
}
document.body.dataset.view = 'protect';
</script></body>`));
writeFileSync(join(out, "method.html"), method);
writeFileSync(join(out, "ethics.html"), ethics);
writeFileSync(join(out, "products/index.html"), productIndex);
for (const entry of registry) writeFileSync(join(out, "products", `${entry.product.id}.html`), productPage(entry));
console.log(`built ${registry.length + 4} pages from ${registry.length} registry entries and ${runs.length} runs`);
