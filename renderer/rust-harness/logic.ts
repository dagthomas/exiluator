// The price-check logic of the renderer as plain functions of plain values: what
// rust-anything records, and what the Rust port has to reproduce.
//
// Every value goes through JSON between the stages, as it does in the app, where the
// stages run in Rust and the web UI holds the item and the presets in between. (So a
// NaN in a parsed item, which only malformed text produces, reaches the next stage as
// null.)
import fs from "node:fs";
import path from "node:path";
import { init } from "@/assets/data";
import { parseClipboard } from "@/parser";
import { createPresets } from "@/web/price-check/filters/create-presets";
import {
  createTradeRequest,
  __testExports as tradeInternals,
} from "@/web/price-check/trade/pathofexile-trade";
import { createTradeRequest as createBulkRequest } from "@/web/price-check/trade/pathofexile-bulk";
import { harnessRoot } from "./stubs/paths";
import { defaultHarnessConfig, setHarnessConfig } from "./stubs/config";

/* eslint-disable @typescript-eslint/no-explicit-any */
(globalThis as any).fetch = async (url: string) => {
  const file = path.join(harnessRoot, "../public", url);
  if (!fs.existsSync(file)) {
    return { ok: false, status: 404, text: async () => "", json: async () => null };
  }
  const data = fs.readFileSync(file);
  return {
    ok: true,
    status: 200,
    text: async () => data.toString("utf8"),
    json: async () => JSON.parse(data.toString("utf8")),
    arrayBuffer: async () =>
      data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength),
  };
};

const quiet = { log: console.log, error: console.error, warn: console.warn };
console.log = console.error = console.warn = () => {};
await init(process.env.POE_LANG ?? "en");
if (process.env.POE_HARNESS_VERBOSE) Object.assign(console, quiet);

function plain<T>(value: T): T {
  return value === undefined ? value : JSON.parse(JSON.stringify(value));
}

export interface PresetOptions {
  league: string;
  currency: string | null;
  listingType: "securable" | "any" | "online" | "available" | "onlineleague" | null;
  collapseListings: "app" | "api";
  activateStockFilter: boolean;
  useEn: boolean;
  searchStatRange: number;
  defaultAllSelected: boolean;
}

function presetOptions(opts: PresetOptions) {
  return { ...opts, listingType: opts.listingType ?? undefined };
}

/** How the UI changes a preset before searching: which filters are on, and how wide. */
export interface Tweak {
  /** "keep" leaves each stat filter as created, "all" enables every one, "none" disables every one. */
  stats: "keep" | "all" | "none";
  /** Enables every item filter that can be disabled. */
  enableItemFilters: boolean;
  /** Clears the upper bound of every roll, as the UI does when the field is emptied. */
  clearMax: boolean;
}

function applyTweak(preset: any, tweak: Tweak) {
  for (const stat of preset.stats) {
    if (tweak.stats === "all") stat.disabled = false;
    if (tweak.stats === "none") stat.disabled = true;
    if (tweak.clearMax && stat.roll) stat.roll.max = "";
  }
  if (tweak.enableItemFilters) {
    for (const filter of Object.values<any>(preset.filters)) {
      if (filter && typeof filter === "object" && "disabled" in filter) {
        filter.disabled = false;
      }
    }
  }
}

function parsed(clipboard: string) {
  setHarnessConfig(defaultHarnessConfig());
  return parseClipboard(clipboard);
}

/** `{ ok: item }` or `{ err: message }` for the text the game puts on the clipboard. */
export function parseItem(clipboard: string): unknown {
  const result = parsed(clipboard);
  return result.isOk() ? { ok: plain(result.value) } : { err: result.error };
}

/** The filter presets the price check opens with, or `{ err }` when the text is no item. */
export function itemPresets(clipboard: string, opts: PresetOptions): unknown {
  const result = parsed(clipboard);
  if (result.isErr()) return { err: result.error };
  return { ok: plain(createPresets(plain(result.value), presetOptions(opts))) };
}

/** The search the trade site receives for one preset after the given changes. */
export function tradeRequest(
  clipboard: string,
  opts: PresetOptions,
  presetIndex: number,
  tweak: Tweak,
): unknown {
  const result = parsed(clipboard);
  if (result.isErr()) return { err: result.error };
  const item = plain(result.value);
  const { presets } = plain(createPresets(plain(item), presetOptions(opts)));
  const preset = presets[Math.abs(Math.trunc(presetIndex) || 0) % presets.length];
  applyTweak(preset, tweak);
  return { ok: plain(createTradeRequest(preset.filters, preset.stats, item)) };
}

/** The bulk-exchange search for one preset. */
export function bulkTradeRequest(
  clipboard: string,
  opts: PresetOptions,
  have: string[],
): unknown {
  const result = parsed(clipboard);
  if (result.isErr()) return { err: result.error };
  const item = plain(result.value);
  const { presets } = plain(createPresets(plain(item), presetOptions(opts)));
  return { ok: plain(createBulkRequest(presets[0].filters, item, have)) };
}

/** What a listing from the trade site's fetch API is shown as. Takes the listing as JSON text. */
export function listingDisplayItem(listingJson: string): unknown {
  setHarnessConfig(defaultHarnessConfig());
  let listing: unknown;
  try {
    listing = JSON.parse(listingJson);
  } catch {
    return { err: "not json" };
  }
  if (!listing || typeof listing !== "object" || !("item" in listing)) {
    return { err: "not a listing" };
  }
  return { ok: plain(tradeInternals.parseFetchResult(listing as any)) };
}

// For the fixture generator only: the stages on their own, with JSON in between.
export const stages = {
  parse: (clipboard: string) => parsed(clipboard),
  presets: (item: any, opts: PresetOptions) =>
    createPresets(item, presetOptions(opts)),
  tradeRequest: (filters: any, stats: any, item: any) =>
    createTradeRequest(filters, stats, item),
  bulkRequest: (filters: any, item: any, have: string[]) =>
    createBulkRequest(filters, item, have),
  displayItem: (listing: any) => tradeInternals.parseFetchResult(listing),
  applyTweak,
  plain,
};
