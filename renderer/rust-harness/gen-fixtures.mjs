// Runs the original logic over the corpus and writes what it returned, stage by stage,
// to rust/fixtures/*.jsonl, plus rust/fixtures/inputs.jsonl for `rust-anything record`.
// Run after build.mjs: node rust-harness/gen-fixtures.mjs
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(here, "../../rust/fixtures");
fs.mkdirSync(out, { recursive: true });
const logic = await import(pathToFileURL(path.join(here, "dist/logic.mjs")).href);
const { stages } = logic;

const corpusDir = path.join(here, "corpus");
const corpus = fs
  .readdirSync(corpusDir)
  .filter((f) => f.endsWith(".txt"))
  .sort()
  .map((f) => ({ name: f, text: fs.readFileSync(path.join(corpusDir, f), "utf8") }));

const baseOpts = {
  league: "Standard",
  currency: null,
  listingType: "securable",
  collapseListings: "app",
  activateStockFilter: false,
  useEn: false,
  searchStatRange: 10,
  defaultAllSelected: false,
};
const optVariants = [
  baseOpts,
  { ...baseOpts, searchStatRange: 0, listingType: null, collapseListings: "api" },
  { ...baseOpts, searchStatRange: 25, defaultAllSelected: true, activateStockFilter: true, listingType: "online" },
  { ...baseOpts, useEn: true, currency: "divine", listingType: "any", league: "Hardcore" },
  { ...baseOpts, listingType: "available", currency: "exalted", searchStatRange: 50 },
  { ...baseOpts, listingType: "onlineleague", defaultAllSelected: true },
];
const tweaks = [
  { stats: "keep", enableItemFilters: false, clearMax: false },
  { stats: "all", enableItemFilters: true, clearMax: false },
  { stats: "none", enableItemFilters: false, clearMax: true },
  { stats: "all", enableItemFilters: false, clearMax: true },
];
const haves = [["exalted"], ["divine", "chaos"], []];

const run = (fn) => {
  try {
    return { expected: stages.plain(fn()) };
  } catch (e) {
    return { error: `${e?.constructor?.name ?? "Error"}: ${e?.message ?? e}` };
  }
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const files = {};
const emit = (file, row) => (files[file] ??= []).push(JSON.stringify(row));
let boundaryDiffs = 0;

for (const { name, text } of corpus) {
  emit("parse.jsonl", { name, clipboard: text, ...run(() => {
    const r = stages.parse(text);
    return r.isOk() ? { ok: r.value } : { err: r.error };
  }) });
  emit("inputs.jsonl", { fn: "parseItem", args: [text] });

  const live = stages.parse(text);
  if (live.isErr()) continue;
  const itemJson = stages.plain(live.value);

  optVariants.forEach((opts, optIndex) => {
    // The same stage on the live object and on its JSON copy: the port sees the copy.
    const viaJson = run(() => stages.presets(stages.plain(itemJson), opts));
    const viaLive = run(() => stages.presets(stages.parse(text).value, opts));
    if (!same(viaJson, viaLive)) boundaryDiffs += 1;
    emit("presets.jsonl", { name, item: itemJson, opts, ...viaJson });
    emit("inputs.jsonl", { fn: "itemPresets", args: [text, opts] });
    if (!viaJson.expected) return;

    viaJson.expected.presets.forEach((_, presetIndex) => {
      for (const tweak of optIndex < 3 ? tweaks : tweaks.slice(0, 1)) {
        const preset = stages.plain(viaJson.expected.presets[presetIndex]);
        stages.applyTweak(preset, tweak);
        const item = stages.plain(itemJson);
        const input = stages.plain({ filters: preset.filters, stats: preset.stats, item });
        emit("trade.jsonl", { name, ...input, ...run(() => stages.tradeRequest(preset.filters, preset.stats, item)) });
        emit("inputs.jsonl", { fn: "tradeRequest", args: [text, opts, presetIndex, tweak] });
      }
    });
    if (optIndex < 2) {
      for (const have of haves) {
        const preset = stages.plain(viaJson.expected.presets[0]);
        const item = stages.plain(itemJson);
        const input = stages.plain({ filters: preset.filters, item, have });
        emit("bulk.jsonl", { name, ...input, ...run(() => stages.bulkRequest(preset.filters, item, have)) });
        emit("inputs.jsonl", { fn: "bulkTradeRequest", args: [text, opts, have] });
      }
    }
  });
}

for (const file of ["fetchResponses.json", "fetchResponses2.json"]) {
  const doc = JSON.parse(fs.readFileSync(path.join(here, "../specs/docs", file), "utf8"));
  const listings = Array.isArray(doc) ? doc : (doc.result ?? Object.values(doc).flatMap((v) => v?.result ?? []));
  for (const listing of listings) {
    if (!listing?.item) continue;
    emit("listing.jsonl", { name: `${file}:${listing.id}`, listing, ...run(() => stages.displayItem(stages.plain(listing))) });
    emit("inputs.jsonl", { fn: "listingDisplayItem", args: [JSON.stringify(listing)] });
  }
}

for (const [file, rows] of Object.entries(files)) {
  fs.writeFileSync(path.join(out, file), rows.join("\n") + "\n");
  const errors = rows.filter((r) => r.includes('"error":"')).length;
  process.stdout.write(`${file}: ${rows.length} rows${file === "inputs.jsonl" ? "" : `, ${errors} threw`}\n`);
}
process.stdout.write(`stages that answer differently on a JSON copy of the item: ${boundaryDiffs}\n`);
process.exit(0);
