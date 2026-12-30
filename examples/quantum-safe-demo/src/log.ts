/** Every request the page makes, to the venue or to the wallet, newest first. */

export type Side = "pre" | "post";

export type Entry = { side: Side; where: string; what: string; bytes: number; result: string; ok: boolean };

export const entries: Entry[] = [];

let onChange: () => void = () => {};

export function listen(callback: () => void): void {
  onChange = callback;
}

export function record(entry: Entry): void {
  entries.unshift(entry);
  entries.length = Math.min(entries.length, 8);
  onChange();
}
