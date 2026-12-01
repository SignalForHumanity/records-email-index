import init, { extract_pdf_text, build_report } from "./pkg/records_email_index.js";

const $ = (id) => document.getElementById(id);
const status = (msg) => { $("status").textContent = msg; };
let report = null;
let sortCol = 7;
let sortDir = 1;
let broken = false;

function cell(tr, text) {
  const td = document.createElement("td");
  td.textContent = text;
  tr.appendChild(td);
}

function fillPairs(tableId, pairs) {
  const body = $(tableId).querySelector("tbody");
  body.replaceChildren();
  for (const [k, n] of pairs) {
    const tr = document.createElement("tr");
    cell(tr, k || "(no date)");
    cell(tr, String(n));
    body.appendChild(tr);
  }
}

function renderTable() {
  const q = $("filter").value.trim().toLowerCase();
  const quoted = $("showQuoted").checked;
  const dupes = $("showDupes").checked;
  const rows = report.rows.filter((r) =>
    (quoted || r[1] !== "quoted") &&
    (dupes || r[14] === "") &&
    (!q || [r[9], r[10], r[11], r[12], r[13]].join(" ").toLowerCase().includes(q)));
  const num = sortCol === 0 || sortCol === 4;
  rows.sort((a, b) => {
    const x = num ? Number(a[sortCol]) : a[sortCol];
    const y = num ? Number(b[sortCol]) : b[sortCol];
    if (x === y) return Number(a[0]) - Number(b[0]);
    if (x === "") return 1;
    if (y === "") return -1;
    return (x < y ? -1 : 1) * sortDir;
  });
  const body = $("index").querySelector("tbody");
  const frag = document.createDocumentFragment();
  for (const r of rows) {
    const tr = document.createElement("tr");
    if (r[1] === "quoted") tr.className = "quoted";
    if (r[14] !== "") tr.className += " dupe";
    cell(tr, r[0]);
    cell(tr, r[7] || r[8]);
    cell(tr, r[9]);
    cell(tr, r[10] + (r[11] ? "  (cc: " + r[11] + ")" : ""));
    cell(tr, r[12] + (r[13] ? "  [attachments: " + r[13] + "]" : ""));
    cell(tr, r[1] + (r[14] ? " (repeat of #" + r[14] + ")" : ""));
    cell(tr, r[5]);
    cell(tr, r[6]);
    cell(tr, r[3]);
    frag.appendChild(tr);
  }
  body.replaceChildren(frag);
}

function render() {
  const t = report.totals;
  const s = $("summary");
  s.replaceChildren();
  const add = (text) => { const p = document.createElement("p"); p.textContent = text; s.appendChild(p); };
  const pages = report.files.reduce((a, f) => a + f.pages, 0);
  add(`${report.files.length} file(s), ${pages} page(s).`);
  add(`${t.unique} distinct emails found (${t.rows} headers including repeats), in ${t.documents} printed document(s).`);
  const dated = report.months.map((m) => m[0]);
  if (dated.length) add(`From ${dated[0]} to ${dated[dated.length - 1]}.`);
  if (t.undated) add(`${t.undated} header(s) had a date that could not be read; see "Date" for the printed text.`);
  const w = $("warnings");
  w.replaceChildren();
  for (const f of report.files) {
    if (f.empty_pages > 0) {
      const d = document.createElement("div");
      d.className = "warn";
      d.textContent = `${f.name}: ${f.empty_pages} of ${f.pages} page(s) have no text. They are probably scanned images; run OCR on the file to include them.`;
      w.appendChild(d);
    }
  }
  if (t.rows === 0) {
    const d = document.createElement("div");
    d.className = "warn";
    d.textContent = "No email headers were found. If the PDF is scanned, run OCR first; otherwise its layout may be one this page does not know yet.";
    w.appendChild(d);
  }
  fillPairs("senders", report.senders.slice(0, 25));
  fillPairs("months", report.months);
  $("results").hidden = false;
  renderTable();
}

async function handle(fileList) {
  if (broken) { status("Please reload the page before trying another file."); return; }
  const files = Array.from(fileList);
  if (!files.length) return;
  const names = [];
  const texts = [];
  for (const [i, f] of files.entries()) {
    status(`Reading ${f.name} (${i + 1} of ${files.length})…`);
    await new Promise((r) => setTimeout(r, 30));
    try {
      if (f.name.toLowerCase().endsWith(".txt") || f.type === "text/plain") {
        texts.push(await f.text());
      } else {
        texts.push(extract_pdf_text(new Uint8Array(await f.arrayBuffer())));
      }
      names.push(f.name);
    } catch (e) {
      if (e instanceof WebAssembly.RuntimeError) {
        broken = true;
        status(`${f.name} could not be read (the PDF reader crashed on it). Reload the page, and try printing that file to a new PDF first.`);
        return;
      }
      status(`${f.name}: ${e}`);
      return;
    }
  }
  status("Finding emails…");
  await new Promise((r) => setTimeout(r, 30));
  report = JSON.parse(build_report(names, texts));
  status("Done.");
  render();
}

function download() {
  const blob = new Blob(["\ufeff" + report.csv], { type: "text/csv;charset=utf-8" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = "email-index.csv";
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

await init();
$("files").addEventListener("change", (e) => handle(e.target.files));
const drop = $("drop");
drop.addEventListener("dragover", (e) => { e.preventDefault(); drop.classList.add("over"); });
drop.addEventListener("dragleave", () => drop.classList.remove("over"));
drop.addEventListener("drop", (e) => { e.preventDefault(); drop.classList.remove("over"); handle(e.dataTransfer.files); });
$("download").addEventListener("click", download);
for (const id of ["filter", "showQuoted", "showDupes"]) $(id).addEventListener("input", renderTable);
const heads = $("index").querySelectorAll("th");
function markSort() {
  for (const th of heads) {
    if (Number(th.dataset.col) === sortCol) th.setAttribute("aria-sort", sortDir > 0 ? "ascending" : "descending");
    else th.removeAttribute("aria-sort");
  }
}
for (const th of heads) {
  th.querySelector("button").addEventListener("click", () => {
    const c = Number(th.dataset.col);
    sortDir = c === sortCol ? -sortDir : 1;
    sortCol = c;
    markSort();
    renderTable();
  });
}
markSort();
