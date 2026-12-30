import { type Entry, type Side, entries } from "./log";
import { logo } from "./logo";
import { type Place, type StepId, current, done, extra, help, items, model, rows, steps, titles } from "./model";
import { addressOf } from "./wasm/demo";

/** The steps whose explanation is open, as `side.step`. */
export const open = new Set<string>();

function esc(text: string): string {
  return text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c] ?? c);
}

function short(address: string): string {
  return `${address.slice(0, 6)}...${address.slice(-4)}`;
}

function money(amount: string): string {
  const n = Number(amount);
  return Number.isFinite(n) ? n.toFixed(2) : amount;
}

function size(bytes: number): string {
  if (bytes === 0) return "";
  return bytes < 1000 ? `${bytes} B` : `${(bytes / 1000).toFixed(1)} KB`;
}

function sideOf(which: Side) {
  return which === "pre" ? model.pre : model.post;
}

function head(which: Side): string {
  const m = sideOf(which);
  const last = m.last;
  const time = !last ? "-" : last.signMs === null ? "Wallet" : `${last.signMs < 1 ? last.signMs.toFixed(2) : Math.round(last.signMs)} ms`;
  return `
    <header class="colhead" data-side="${which}">
      <h2>${which === "pre" ? "Pre-quantum" : "Post-quantum"}</h2>
      <p class="scheme">${which === "pre" ? "ECDSA, /exchange" : "ECDSA + SLH-DSA, /core"}</p>
      <div class="stats">
        <div><span class="big">${last ? `${last.signatureBytes.toLocaleString("en-US")} B` : "-"}</span><span class="small">signature</span></div>
        <div><span class="big">${time}</span><span class="small">to sign</span></div>
      </div>
      <p class="by">${last ? `Last signed by ${esc(last.by)}` : "Nothing signed yet"}</p>
      ${which === "post" ? `<p class="legend"><span class="swatch"></span>Steps only the quantum-safe side needs</p>` : `<p class="legend"></p>`}
    </header>`;
}

function button(action: string, label: string, busy: string | undefined, disabled = false): string {
  const off = busy || disabled ? " disabled" : "";
  return `<button class="btn" data-action="${action}"${off}${busy ? ' aria-busy="true"' : ""}>${esc(busy ?? label)}</button>`;
}

/** What a finished step shows. */
function result(which: Side, step: StepId): string {
  const m = sideOf(which);
  switch (step) {
    case "connect":
    case "create":
      return `<span class="mono">${short(m.address ?? "")}</span>`;
    case "fund":
      return `${money(String(Number(m.perp) + Number(m.spot)))} USDC`;
    case "key":
      return `Set <button class="link" data-action="post.clear"${m.busy.key ? " disabled" : ""}>${m.busy.key ? esc(m.busy.key) : "Clear"}</button>`;
    case "agent":
      return m.agentSecret ? `<span class="mono">${short(addressOf(m.agentSecret))}</span>` : "";
    case "move":
      return "";
  }
}

/** What the current step shows: its button, and a line when it needs something first. */
function controls(which: Side, step: StepId): string {
  const m = sideOf(which);
  const busy = m.busy[step];
  if (step === "move") {
    const note = which === "post" ? `<p class="line">Signed by the agent with ECDSA only.</p>` : "";
    return `
      <div class="pair">${button(`${which}.move.perp`, "1 USDC to perp", busy)}${button(`${which}.move.spot`, "1 USDC to spot", busy)}</div>
      <p class="line">Spot ${money(m.spot)}, perp ${money(m.perp)}. No wallet prompt.</p>
      ${note}`;
  }
  if (step === "fund") {
    const noWallet = !model.pre.address;
    return `${button("post.fund", "Send 10 USDC", busy, noWallet)}<p class="line">${noWallet ? "Connect your wallet on the left first." : "From your wallet, to this account."}</p>`;
  }
  const label: Record<StepId, string> = {
    connect: "Connect",
    create: "Create",
    fund: "",
    key: "Set key",
    agent: "Approve",
    move: "",
  };
  return button(`${which}.${step}`, label[step], busy);
}

function stepCell(which: Side, step: StepId | null): string {
  if (step === null) return `<div class="step empty" aria-hidden="true"></div>`;
  const m = sideOf(which);
  const number = steps(which).indexOf(step) + 1;
  const state = done(which, step) ? "done" : current(which) === step ? "current" : "locked";
  const body = state === "done" ? `<div class="result">${result(which, step)}</div>` : state === "current" ? controls(which, step) : "";
  const error = m.error[step] ? `<p class="line error">${esc(m.error[step] ?? "")}</p>` : "";
  const key = `${which}.${step}`;
  const answer = help[which][step];
  const isOpen = open.has(key);
  const helpButton = answer
    ? `<button class="help" data-help="${key}" aria-expanded="${isOpen}" aria-label="What is this?">?</button>`
    : "";
  const explanation = answer && isOpen ? `<p class="explain">${esc(answer)}</p>` : "";
  const isExtra = which === "post" && extra.includes(step) ? ' data-extra="true"' : "";
  return `
    <div class="step" data-side="${which}" data-state="${state}"${isExtra}>
      <div class="step-head"><span class="num">${state === "done" ? "&#10003;" : number}</span><span class="step-title">${titles[step]}</span>${helpButton}</div>
      ${explanation}${body}${error}
    </div>`;
}

const places: Array<[Place, string, string]> = [
  ["wallet", "Wallet", "Holds your key. The page never sees it."],
  ["memory", "Page memory", "Cleared when the page reloads."],
  ["storage", "Browser storage", "Kept after a reload. Not encrypted."],
  ["venue", "Hyperliquid", "Public. Read back through /info."],
];

function boxes(): string {
  const all = items();
  return places
    .map(([place, title, caption]) => {
      const chips = all
        .filter((item) => item.place === place)
        .map((item) => `<li class="chip" data-side="${item.side}"><span class="dot"></span>${esc(item.name)}</li>`)
        .join("");
      return `<section class="box"><h3>${title}</h3><p class="caption">${caption}</p><ul class="chips">${chips || `<li class="nothing">Nothing</li>`}</ul></section>`;
    })
    .join("");
}

function request(entry: Entry): string {
  return `
    <li data-side="${entry.side}" data-ok="${entry.ok}">
      <span class="dot"></span>
      <span class="mono">${esc(entry.where)}</span>
      <span class="mono what">${esc(entry.what)}</span>
      <span class="mono size">${size(entry.bytes)}</span>
      <span class="result-text">${esc(entry.result)}</span>
    </li>`;
}

export function render(): string {
  return `
    <div class="page">
      <header class="topbar">
        <span class="logo">${logo}</span>
        <h1>Quantum-safe signing</h1>
        <span class="net">testnet</span>
      </header>
      <main class="board">
        ${head("pre")}
        ${head("post")}
        ${rows.map(([left, right]) => stepCell("pre", left) + stepCell("post", right)).join("")}
      </main>
      <h2 class="section">Where things are</h2>
      <div class="boxes">${boxes()}</div>
      <h2 class="section">Requests</h2>
      ${entries.length ? `<ul class="requests">${entries.map(request).join("")}</ul>` : `<p class="nothing">None yet</p>`}
    </div>`;
}
