/** What the page knows, and the steps each side takes. */

import type { PqAccount } from "./wasm/demo";
import type { Side } from "./log";

export type StepId = "connect" | "create" | "fund" | "key" | "agent" | "move";

/** The last signature a side made: its size, how long it took (`null` in the wallet) and who signed. */
export type Stat = { signatureBytes: number; signMs: number | null; by: string };

export type SideModel = {
  address: string | null;
  perp: string;
  spot: string;
  agentSecret: string | null;
  agentApproved: boolean;
  last: Stat | null;
  busy: Partial<Record<StepId, string>>;
  error: Partial<Record<StepId, string>>;
};

export type Model = { pre: SideModel; post: SideModel & { account: PqAccount | null; keySet: boolean } };

const side = (): SideModel => ({
  address: null,
  perp: "0",
  spot: "0",
  agentSecret: null,
  agentApproved: false,
  last: null,
  busy: {},
  error: {},
});

export const model: Model = { pre: side(), post: { ...side(), account: null, keySet: false } };

/** Each row of the page: the left step and the right step side by side; `null` where a side has none. */
export const rows: Array<[StepId | null, StepId]> = [
  ["connect", "create"],
  [null, "fund"],
  [null, "key"],
  ["agent", "agent"],
  ["move", "move"],
];

export const titles: Record<StepId, string> = {
  connect: "Connect wallet",
  create: "Create account",
  fund: "Fund it",
  key: "Quantum-safe key",
  agent: "Approve agent",
  move: "Move funds",
};

/** The answer behind each step's "?": the question someone new to this would ask. */
export const help: Record<"pre" | "post", Partial<Record<StepId, string>>> = {
  pre: {
    connect:
      "Your wallet holds your key and signs each request; the page never sees the key. This is how Hyperliquid works today: one ECDSA signature, which a large quantum computer could forge.",
    agent:
      "An agent is a second key, held by this page. Your wallet signs once to allow it. After that the agent signs transfers and trades without a wallet prompt. It cannot withdraw.",
    move: "The agent moves 1 USDC between your spot and perp balances. It signs in the page, so there is no wallet prompt. The request goes to /exchange.",
  },
  post: {
    create:
      "Why not your wallet? Quantum-safe requests go to /core, which needs a signature over a raw hash. Browser wallets do not sign raw hashes (MetaMask turned it off for safety), and wallets do not support SLH-DSA keys yet. So the page makes a new testnet account and holds its two keys: ECDSA and SLH-DSA.",
    fund: "The new account is empty, and Hyperliquid refuses actions from an account with no deposit. Your wallet sends it 10 testnet USDC.",
    key: "Registers the account's SLH-DSA public key with Hyperliquid. SLH-DSA (FIPS 205) is a signature scheme quantum computers are not expected to break. From then on every request from the account needs both signatures. One SLH-DSA signature is 7,856 bytes and takes about half a second in the browser.",
    agent:
      "The same as on the left, but the approval carries both signatures, so a forged ECDSA signature alone cannot approve an agent.",
    move: "The agent moves 1 USDC between spot and perp, with no prompt. Hyperliquid does not take a quantum-safe key for an agent yet, so the agent signs with ECDSA only.",
  },
};

/** Steps the post-quantum side takes that the pre-quantum side does not. */
export const extra: StepId[] = ["create", "fund", "key"];

function hasFunds(m: SideModel): boolean {
  return Number(m.perp) > 0 || Number(m.spot) > 0;
}

/** Whether a step is finished. Moving funds never is: it can be done again. */
export function done(which: Side, step: StepId): boolean {
  const m = which === "pre" ? model.pre : model.post;
  switch (step) {
    case "connect":
    case "create":
      return m.address !== null;
    case "fund":
      return hasFunds(m);
    case "key":
      return model.post.keySet;
    case "agent":
      return m.agentApproved;
    case "move":
      return false;
  }
}

/** The steps of one side, in order. */
export function steps(which: Side): StepId[] {
  return rows.map(([left, right]) => (which === "pre" ? left : right)).filter((step): step is StepId => step !== null);
}

/** The first unfinished step: the one with a button. */
export function current(which: Side): StepId {
  return steps(which).find((step) => !done(which, step)) ?? "move";
}

/** Where an item can be kept. */
export type Place = "wallet" | "memory" | "storage" | "venue";

export type Item = { side: Side; name: string; place: Place };

/** Each item the page has made or read, once for each place it is kept. */
export function items(): Item[] {
  const list: Item[] = [];
  const add = (side: Side, name: string, ...places: Place[]) => places.forEach((place) => list.push({ side, name, place }));
  const { pre, post } = model;
  if (pre.address) add("pre", "Wallet key", "wallet");
  if (pre.agentSecret) add("pre", "Agent key", "memory", "storage");
  if (post.account) {
    add("post", "ECDSA key", "memory", "storage");
    add("post", "Quantum-safe key", "memory", "storage");
  }
  if (post.agentSecret) add("post", "Agent key", "memory", "storage");
  if (pre.agentApproved) add("pre", "Agent approval", "venue");
  if (post.keySet) add("post", "Quantum-safe public key", "venue");
  if (post.agentApproved) add("post", "Agent approval", "venue");
  if (pre.address) add("pre", "Balances", "venue", "memory");
  if (post.account) add("post", "Balances", "venue", "memory");
  return list;
}
