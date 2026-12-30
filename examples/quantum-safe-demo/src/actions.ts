/** What each button does. The wallet signs on the left; the page's keys, in wasm, sign on the right. */

import { type Side } from "./log";
import { type StepId, model } from "./model";
import { agents, balances, core, exchange, slhKey } from "./venue";
import { connect, signTypedData } from "./wallet";
import { PqAccount, addressOf, agentMove, newKey, walletBody, walletTypedData } from "./wasm/demo";

const STORE = { preAgent: "pre.agent", postEcdsa: "post.ecdsa", postSlh: "post.slh", postAgent: "post.agent" };

let lastNonce = 0;

/** Milliseconds, and never the same twice. */
function nonce(): number {
  lastNonce = Math.max(Date.now(), lastNonce + 1);
  return lastNonce;
}

/** Lets the page show "Signing" before the wasm module holds the thread. */
function paint(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve, 0)));
}

let draw: () => void = () => {};

export function onDraw(callback: () => void): void {
  draw = callback;
}

function sideOf(which: Side) {
  return which === "pre" ? model.pre : model.post;
}

function agentSecret(which: Side): string {
  const side = sideOf(which);
  if (!side.agentSecret) {
    side.agentSecret = newKey();
    localStorage.setItem(which === "pre" ? STORE.preAgent : STORE.postAgent, side.agentSecret);
  }
  return side.agentSecret;
}

function wallet(): string {
  if (!model.pre.address) throw new Error("Connect your wallet on the left first");
  return model.pre.address;
}

function account(): PqAccount {
  if (!model.post.account || !model.post.address) throw new Error("Create the account first");
  return model.post.account;
}

/** The wallet signs `kind`; the body goes to /exchange. */
async function walletAction(step: StepId, kind: string, target: string, value: string, what: string, which: Side = "pre"): Promise<void> {
  const address = wallet();
  sideOf(which).busy[step] = "Confirm in wallet";
  draw();
  const at = nonce();
  const signature = await signTypedData(address, walletTypedData(kind, target, value, at));
  sideOf(which).busy[step] = "Sending";
  draw();
  await exchange("pre", what, walletBody(kind, target, value, at, signature));
  model.pre.last = { signatureBytes: 65, signMs: null, by: "wallet" };
}

/** The page signs; the body goes to /exchange or /core. Records the signature's size and time. */
async function pageAction(
  which: Side,
  step: StepId,
  what: string,
  by: string,
  sign: (at: number) => { body: string; signatureBytes: number },
): Promise<void> {
  const side = sideOf(which);
  side.busy[step] = "Signing";
  draw();
  await paint();
  const started = performance.now();
  const signed = sign(nonce());
  side.last = { signatureBytes: signed.signatureBytes, signMs: performance.now() - started, by };
  side.busy[step] = "Sending";
  draw();
  await (which === "pre" ? exchange : core)(which, what, signed.body);
}

export async function refresh(which: Side): Promise<void> {
  try {
    const side = sideOf(which);
    if (!side.address) return;
    Object.assign(side, await balances(which, side.address));
    if (which === "post" && model.post.account) {
      model.post.keySet = (await slhKey(side.address)) !== null;
      model.post.account.setKeySet(model.post.keySet);
    }
    if (side.agentSecret) {
      side.agentApproved = (await agents(which, side.address)).includes(addressOf(side.agentSecret).toLowerCase());
    }
  } catch {
    // Each read is in the request list with its result.
  } finally {
    draw();
  }
}

/** Keys saved by an earlier visit. */
export function restore(): void {
  model.pre.agentSecret = localStorage.getItem(STORE.preAgent);
  model.post.agentSecret = localStorage.getItem(STORE.postAgent);
  const ecdsa = localStorage.getItem(STORE.postEcdsa);
  const slh = localStorage.getItem(STORE.postSlh);
  if (ecdsa && slh) {
    model.post.account = PqAccount.restore(ecdsa, slh);
    model.post.address = model.post.account.address().toLowerCase();
  }
}

const handlers: Record<string, () => Promise<void>> = {
  "pre.connect": async () => {
    model.pre.busy.connect = "Confirm in wallet";
    draw();
    model.pre.address = await connect();
    await refresh("pre");
  },
  "pre.agent": async () => {
    await walletAction("agent", "agent", addressOf(agentSecret("pre")), "", "approveAgent");
    await refresh("pre");
  },
  "pre.move.perp": () => agentMoves("pre", "perp"),
  "pre.move.spot": () => agentMoves("pre", "spot"),
  "post.create": async () => {
    const created = PqAccount.create();
    localStorage.setItem(STORE.postEcdsa, created.ecdsaSecret());
    localStorage.setItem(STORE.postSlh, created.slhSecret());
    model.post.account = created;
    model.post.address = created.address().toLowerCase();
    await refresh("post");
  },
  "post.fund": async () => {
    await walletAction("fund", "fund", model.post.address ?? "", "10", "spotSend", "post");
    await refresh("post");
  },
  "post.key": async () => {
    const pq = account();
    await pageAction("post", "key", "setAuthState", "ECDSA + quantum-safe key", (at) => pq.setKey(at));
    await refresh("post");
  },
  "post.clear": async () => {
    const pq = account();
    await pageAction("post", "key", "setAuthState", "ECDSA + quantum-safe key", (at) => pq.clearKey(at));
    await refresh("post");
  },
  "post.agent": async () => {
    const pq = account();
    const agent = addressOf(agentSecret("post"));
    const by = model.post.keySet ? "ECDSA + quantum-safe key" : "ECDSA";
    await pageAction("post", "agent", "approveAgent", by, (at) => pq.sign("agent", agent, "", at));
    await refresh("post");
  },
  "post.move.perp": () => agentMoves("post", "perp"),
  "post.move.spot": () => agentMoves("post", "spot"),
};

/** The side's agent moves 1 USDC to `direction`, with no wallet prompt. */
async function agentMoves(which: Side, direction: "perp" | "spot"): Promise<void> {
  const side = sideOf(which);
  const secret = side.agentSecret;
  const master = which === "pre" ? wallet() : (account(), model.post.address ?? "");
  if (!secret) throw new Error("Approve the agent first");
  await pageAction(which, "move", "agentSendAsset", "agent", (at) => agentMove(secret, master, direction, "1", at, which === "post"));
  await refresh(which);
}

/** Runs one button's action, showing its progress and the venue's words if it fails. */
export async function run(action: string): Promise<void> {
  const handler = handlers[action];
  if (!handler) return;
  const [which, name] = action.split(".") as [Side, string];
  const step = (name === "clear" ? "key" : name) as StepId;
  const side = sideOf(which);
  if (side.busy[step]) return;
  side.busy[step] = "Working";
  delete side.error[step];
  draw();
  try {
    await handler();
  } catch (error) {
    side.error[step] = error instanceof Error ? error.message : String(error);
  } finally {
    delete side.busy[step];
    draw();
  }
}
