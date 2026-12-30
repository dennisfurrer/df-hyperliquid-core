/** Hyperliquid testnet: reads from /info, signed bodies to /exchange and /core. Each is logged. */

import { type Side, record } from "./log";

const API = "https://api.hyperliquid-testnet.xyz";

/** The venue's answer to an action, in its words when it refuses. */
export class Refused extends Error {}

async function post(side: Side, path: string, what: string, body: string): Promise<unknown> {
  const bytes = new TextEncoder().encode(body).length;
  let text = "";
  try {
    const response = await fetch(`${API}${path}`, { method: "POST", headers: { "Content-Type": "application/json" }, body });
    text = await response.text();
    if (!response.ok) throw new Refused(`HTTP ${response.status}: ${text.slice(0, 120)}`);
    const answer: unknown = JSON.parse(text);
    const refused = refusal(answer);
    record({ side, where: path, what, bytes, result: refused ?? "ok", ok: refused === null });
    if (refused !== null) throw new Refused(refused);
    return answer;
  } catch (error) {
    if (!(error instanceof Refused)) {
      record({ side, where: path, what, bytes, result: "no answer", ok: false });
    } else if (!text.startsWith("{") && !text.startsWith("[")) {
      record({ side, where: path, what, bytes, result: error.message, ok: false });
    }
    throw error;
  }
}

/** `{"status":"err","response":"..."}`, or an order status with an error, as text; `null` when accepted. */
function refusal(answer: unknown): string | null {
  if (typeof answer !== "object" || answer === null || !("status" in answer)) return null;
  const { status, response } = answer as { status: unknown; response: unknown };
  if (status === "err") return typeof response === "string" ? response : JSON.stringify(response);
  return null;
}

export function info<T>(side: Side, request: { type: string; [key: string]: unknown }): Promise<T> {
  return post(side, "/info", request.type, JSON.stringify(request)) as Promise<T>;
}

export function exchange(side: Side, what: string, body: string): Promise<unknown> {
  return post(side, "/exchange", what, body);
}

export function core(side: Side, what: string, body: string): Promise<unknown> {
  return post(side, "/core", what, body);
}

/** Perp account value and spot USDC of `user`. */
export async function balances(side: Side, user: string): Promise<{ perp: string; spot: string }> {
  const [perp, spot] = await Promise.all([
    info<{ marginSummary: { accountValue: string } }>(side, { type: "clearinghouseState", user }),
    info<{ balances: Array<{ coin: string; total: string }> }>(side, { type: "spotClearinghouseState", user }),
  ]);
  const usdc = spot.balances.find((balance) => balance.coin === "USDC")?.total ?? "0";
  return { perp: perp.marginSummary.accountValue, spot: usdc };
}

/** The agents `user` has approved by name. */
export async function agents(side: Side, user: string): Promise<string[]> {
  const list = await info<Array<{ address: string }>>(side, { type: "extraAgents", user });
  return list.map((agent) => agent.address.toLowerCase());
}

/** The SLH-DSA public key `user` has set, if any. */
export async function slhKey(user: string): Promise<string | null> {
  const state = await info<{ slhPubKey: string | null }>("post", { type: "userAuthState", user });
  return state.slhPubKey ? state.slhPubKey.toLowerCase() : null;
}
