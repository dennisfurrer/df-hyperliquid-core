/** The browser wallet (EIP-1193). It signs the pre-quantum side's actions as EIP-712 typed data. */

import { record } from "./log";

type Provider = { request(args: { method: string; params?: unknown[] }): Promise<unknown> };

/** Arbitrum Sepolia: the chain testnet's user-signed actions are signed under (0x66eee). */
const SIGNING_CHAIN = {
  chainId: "0x66eee",
  chainName: "Arbitrum Sepolia",
  nativeCurrency: { name: "ETH", symbol: "ETH", decimals: 18 },
  rpcUrls: ["https://sepolia-rollup.arbitrum.io/rpc"],
  blockExplorerUrls: ["https://sepolia.arbiscan.io"],
};

function provider(): Provider {
  const ethereum = (window as unknown as { ethereum?: Provider }).ethereum;
  if (!ethereum) throw new Error("No wallet found in this browser");
  return ethereum;
}

async function call(what: string, method: string, params?: unknown[]): Promise<unknown> {
  try {
    const answer = await provider().request(params ? { method, params } : { method });
    record({ side: "pre", where: "wallet", what, bytes: 0, result: "ok", ok: true });
    return answer;
  } catch (error) {
    const message = (error as { message?: string }).message ?? String(error);
    record({ side: "pre", where: "wallet", what, bytes: 0, result: message.slice(0, 60), ok: false });
    throw error;
  }
}

/** Asks for the account and moves the wallet to the signing chain. */
export async function connect(): Promise<string> {
  const accounts = (await call("connect", "eth_requestAccounts")) as string[];
  const address = accounts[0];
  if (!address) throw new Error("The wallet gave no account");
  try {
    await call("switch chain", "wallet_switchEthereumChain", [{ chainId: SIGNING_CHAIN.chainId }]);
  } catch (error) {
    if ((error as { code?: number }).code !== 4902) throw error;
    await call("add chain", "wallet_addEthereumChain", [SIGNING_CHAIN]);
  }
  return address.toLowerCase();
}

/** The wallet's signature over `typedData` (the JSON `eth_signTypedData_v4` takes). */
export async function signTypedData(address: string, typedData: string): Promise<string> {
  return (await call("sign", "eth_signTypedData_v4", [address, typedData])) as string;
}
