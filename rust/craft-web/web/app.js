// The craft check in the browser: the same rules as the app's craft window (the `craft` crate,
// compiled to WebAssembly), drawn the same way.
//
// The item comes in the address after `#i=`: its text, deflated and base64url-encoded. It never
// goes to the server (browsers don't send what follows `#`).

import init, { Craft, data_version } from "./pkg/craft_web.js";

const $main = document.getElementById("main");
let icons = {};
let craft = null;
let info = null;
let shown = null;
let state = { currencies: [], omens: [], targets: [], open: new Set(), augmentKind: null, error: null };

// ---- the item in the address -----------------------------------------------------------------

const b64url = (bytes) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const unb64url = (text) => Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));

async function pack(text) {
  const stream = new Blob([text]).stream().pipeThrough(new CompressionStream("deflate-raw"));
  return b64url(new Uint8Array(await new Response(stream).arrayBuffer()));
}
async function unpack(code) {
  const stream = new Blob([unb64url(code)]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  return await new Response(stream).text();
}
const itemCode = () => new URLSearchParams(location.hash.slice(1)).get("i");

// ---- small helpers ---------------------------------------------------------------------------

const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const up = (s) => String(s ?? "").toUpperCase();
const mono = (text, style = "", cls = "") => `<span class="mono ${cls}" style="${style}">${esc(text)}</span>`;
const color = (c) => `color:${c}`;
const C = { lime: "var(--lime)", violet: "var(--violet)", amber: "var(--amber)", warn: "var(--warn)", dim: "var(--dim)", muted: "var(--muted)", text: "var(--text)" };
const PREFIX = "#a58cff", SUFFIX = "#4fd6c0";
const sideColor = (kind) => (kind === "prefix" ? PREFIX : SUFFIX);

function icon(name, w, h = w, dim = false) {
  const file = icons[name];
  const img = file ? `<img src="icons/${file}" alt="" loading="lazy" class="${dim ? "dim" : ""}">` : "";
  return `<span class="icon" style="width:${w}px;height:${h}px">${img}</span>`;
}

function pct(x) {
  const p = x * 100;
  if (p >= 9.95) return `${Math.round(p)} %`;
  if (p >= 0.1) return `${p.toFixed(1)} %`;
  return "< 0.1 %";
}
const chanceLabel = (c) => (c ? (c.chance == null ? "?" : `${c.partial ? "≥ " : ""}${pct(c.chance)}`) : null);

function amount(v) {
  if (v >= 100 || Math.abs(v - Math.round(v)) < 0.005) return v.toFixed(0);
  if (v >= 10) return v.toFixed(1);
  return v.toFixed(2).replace(/0+$/, "").replace(/\.$/, "");
}

function tierColor(tier, of) {
  const rank = (tier - 1) / Math.max(of, 1);
  if (tier <= 2 || rank < 0.25) return C.lime;
  if (rank < 0.6) return C.amber;
  return C.warn;
}

const rarityColor = (r) => ({ Unique: "#e9955a", Rare: "#f3dc72", Magic: "#8fb2ff", Normal: "#d5d6dc" })[r] ?? "#6fd6c8";

// Words coloured by what they are, numbers in bold white (rust/price-ui/src/stat_colors.rs).
const FIRE = "#ff6a55", COLD = "#5fb4ff", LIGHTNING = "#ffd54a", CHAOS = "#d070ff", EVASION = "#7bdc6e",
  PHYSICAL = "#d2b48c", LIFE = "#ff5f7e", MANA = "#4f8dff", SPIRIT = "#e9d8a6", ELEMENTAL = "#ffa64d";
const WORDS = [
  ["all Elemental Resistances", ELEMENTAL], ["Elemental Resistances", ELEMENTAL], ["Elemental Damage", ELEMENTAL],
  ["Fire Resistance", FIRE], ["Cold Resistance", COLD], ["Lightning Resistance", LIGHTNING], ["Chaos Resistance", CHAOS],
  ["Energy Shield", COLD], ["Physical Damage", PHYSICAL], ["all Attributes", ELEMENTAL], ["Strength", FIRE],
  ["Dexterity", EVASION], ["Intelligence", COLD], ["Armour", FIRE], ["Evasion Rating", EVASION], ["Evasion", EVASION],
  ["maximum Life", LIFE], ["Life", LIFE], ["maximum Mana", MANA], ["Mana", MANA], ["Spirit", SPIRIT], ["Fire", FIRE],
  ["Ignite", FIRE], ["Cold", COLD], ["Freeze", COLD], ["Chill", COLD], ["Lightning", LIGHTNING], ["Shock", LIGHTNING],
  ["Chaos", CHAOS], ["Poison", CHAOS], ["Physical", PHYSICAL], ["Bleeding", PHYSICAL], ["Elemental", ELEMENTAL],
];
const isWord = (ch) => !!ch && /[\p{L}\p{N}']/u.test(ch);

function tinted(text) {
  text = String(text ?? "");
  const runs = [];
  for (const [word, c] of WORDS) {
    let at = text.indexOf(word);
    while (at !== -1) {
      let end = at + word.length;
      if (text[end] === "s" && !isWord(text[end + 1])) end++;
      const free = !isWord(text[at - 1]) && !isWord(text[end]);
      if (free && !runs.some((r) => r.start < end && at < r.end)) runs.push({ start: at, end, style: `color:${c}` });
      at = text.indexOf(word, at + 1);
    }
  }
  const num = /(?:[+\-(]?\d[\d.%()\-–]*)/g;
  for (const m of text.matchAll(num)) {
    const start = m.index, end = start + m[0].length;
    if (!runs.some((r) => r.start < end && start < r.end)) runs.push({ start, end, style: "color:#fff;font-weight:700" });
  }
  runs.sort((a, b) => a.start - b.start);
  let out = "", at = 0;
  for (const r of runs) {
    out += esc(text.slice(at, r.start)) + `<span style="${r.style}">${esc(text.slice(r.start, r.end))}</span>`;
    at = r.end;
  }
  return out + esc(text.slice(at));
}

// The game's text on one line: its line breaks fall mid-sentence, or between sentences.
function prose(text) {
  const GOES_ON = ["a", "an", "the", "to", "of", "on", "in", "with", "and", "or", "by", "for", "from", "your"];
  let out = "";
  for (const line of String(text ?? "").split("\n").map((l) => l.trim()).filter(Boolean)) {
    if (out) {
      const last = out.split(" ").pop().toLowerCase();
      const ends = /[.!?:,]$/.test(out) || GOES_ON.includes(last);
      out += /^\p{Lu}/u.test(line) && !ends ? ". " : " ";
    }
    out += line;
  }
  return out;
}
const oneLine = (t) => String(t ?? "").replace(/\n/g, " / ");
const familyText = (f) => f.tiers[0]?.text ?? "";
function span(tiers) {
  if (!tiers.length) return "";
  const best = tiers[0], worst = tiers[tiers.length - 1];
  return best.tier !== worst.tier ? `T${best.tier}–T${worst.tier}` : `T${best.tier}`;
}
const SHORT = { Transmute: "TRA", Aug: "AUG", Regal: "REG", Alch: "ALC", Exalted: "EX", Chaos: "CH", Chance: "CHN", Essence: "ESS", Desecrate: "BONE", Reforge: "REF" };
const cur = (id) => info.currencies.find((c) => c.id === id);
const short = (id) => SHORT[id] ?? cur(id)?.short ?? id;
const gradeOf = (id) => state.currencies.find(([c]) => c === id)?.[1] ?? cur(id)?.default_grade ?? "Normal";

function currencyIcon(id, grade, outcome) {
  if (id === "Essence") return "Essence of the Body";
  if (id === "Desecrate") return outcome?.bone ?? "Preserved Jawbone";
  if (id === "Reforge") return outcome?.materials?.[0] ?? "Bloodvial of Komaki";
  const c = cur(id);
  return c?.grades.find((g) => g.grade === grade)?.items?.[0] ?? c?.name ?? id;
}

function section(number, title, note, titleColor = C.dim) {
  return `<div class="section">${mono(number, "", "num")}${mono(title, color(titleColor), "title")}<div class="rule"></div>${mono(note)}</div>`;
}
const btn = (label, action, arg, cls = "") => `<button class="btn ${cls}" data-action="${action}" data-arg="${esc(arg)}">${label}</button>`;

// ---- the sections ----------------------------------------------------------------------------

function hero() {
  const item = info.item;
  const tint = rarityColor(info.rarity);
  let label = `${up(info.rarity)} · ${up(item.class)}`;
  if (item.item_level) label += ` · ILVL ${item.item_level}`;
  const baseName = info.base_name ?? item.base_type;
  const title = item.name ?? baseName;
  const base = item.name ? baseName : null;
  let h = `<div class="wrap" style="gap:6px"><span class="dot" style="width:6px;height:6px;background:${tint}"></span>${mono(label, color(tint))}</div>`;
  h += `<div class="grotesk">${esc(up(title))}</div>`;
  if (base) h += `<div class="serif" style="font-size:22px;color:${tint}">${esc(base)}</div>`;
  const facts = [];
  if (info.defence) facts.push(up(info.defence));
  const self = info.ladder.find((b) => b.this);
  if (self) facts.push(`BASE LV ${self.level}`);
  const ladderOpen = state.open.has("ladder");
  if (facts.length || info.ladder.length > 1) {
    h += `<div class="wrap" style="padding-top:2px">${mono(facts.join(" · "))}`;
    if (info.ladder.length > 1) h += btn(`${info.ladder.length} BASES ${ladderOpen ? "▾" : "▸"}`, "open", "ladder", ladderOpen ? "lit" : "");
    h += `</div>`;
  }
  if (info.dps) {
    const d = info.dps;
    h += `<div class="wrap" style="align-items:flex-end;gap:10px;padding-top:4px"><span class="serif" style="font-size:26px">${amount(d.total)}</span>${mono("DPS")}`;
    for (const [l, v] of [["PHYS", d.physical], ["ELE", d.elemental], ["CHAOS", d.chaos]]) if (v > 0) h += mono(`${l} ${amount(v)}`, color(C.text));
    if (d.physical_at_q20 != null) h += mono(`PHYS AT Q20 ${amount(d.physical_at_q20)}`, color(C.amber));
    h += `</div>`;
  }
  if (info.simple_copy) h += mono("COPIED WITHOUT ADVANCED DESCRIPTIONS: AFFIX KINDS AND TIERS ARE UNKNOWN (USE CTRL+ALT+C)", color(C.amber));
  if (!info.base_name && info.rarity !== "Other") h += mono("THIS BASE ISN'T IN THE CRAFT DATA", color(C.amber));
  if (info.locked) h += mono(up(info.locked), color(C.warn));
  let out = `<div class="hero"><div class="slot">${icon(baseName, 76, 112)}</div><div class="herotext">${h}</div></div>`;
  if (ladderOpen) {
    out += `<div class="tiers" style="padding:8px var(--pad) 0">`;
    for (const b of info.ladder) {
      out += `<div class="tier ${b.this ? "this" : ""}">${icon(b.name, 20)}${mono(`LV ${b.level}`, "", "lv")}<span style="width:170px;font-size:12px;color:${b.this ? C.text : C.dim}">${esc(b.name)}</span>${mono(b.stats)}</div>`;
    }
    out += `</div>`;
  }
  return out;
}

// Each tier's chance with each currency: the family's chance split by the weights of the tiers
// that currency can roll.
function tierChance(tier, family, rollable) {
  if (family?.chance == null) return null;
  const t = rollable.find((x) => x.tier === tier.tier);
  if (!t || t.weight == null) return null;
  const total = rollable.reduce((s, x) => s + (x.weight ?? 0), 0);
  if (total <= 0) return null;
  return { value: (family.chance * t.weight) / total, partial: family.partial || rollable.some((x) => x.weight == null) };
}

function tierList(tiers, current, odds, canRoll) {
  let out = `<div class="tiers">`;
  for (const t of tiers) {
    const isThis = current && current === t.name;
    const rolls = !canRoll || canRoll.some((x) => x.tier === t.tier);
    const chances = odds
      .map(([c, fam, rollable]) => {
        const r = tierChance(t, fam, rollable);
        if (!r) return null;
        const label = `${r.partial ? "≥ " : ""}${pct(r.value)}`;
        return c ? `${short(c)} ${label}` : label;
      })
      .filter(Boolean);
    out += `<div class="tier ${isThis ? "this" : ""}">${mono(`T${t.tier}`, color(rolls ? tierColor(t.tier, tiers.length) : C.muted), "t")}${mono(`LV ${t.level}`, "", "lv")}<span class="tt" style="color:${rolls ? C.text : C.muted}">${esc(oneLine(t.text))}</span>${chances.map((s) => mono(s, color(C.lime) + ";font-weight:700")).join("")}${isThis ? mono("◀ YOURS", color(C.violet)) : ""}</div>`;
  }
  return out + `</div>`;
}

function currentRow(c) {
  const key = `mod${c.index}`;
  const open = state.open.has(key);
  const tier = c.m.tier;
  const of = c.tiers?.length ?? 0;
  const fractured = c.m.qualifier?.includes("Fractured");
  const desecrated = c.m.qualifier?.includes("Desecrated") || c.m.lines.some((l) => l.includes("Unrevealed") || l.includes("Desecrated"));
  let right = "";
  for (const [currency, chance] of c.removed_by) right += mono(chance != null ? `${short(currency)} −${pct(chance)}` : `${short(currency)} MAY GO`, color(C.warn));
  if (c.fracture != null) right += mono(`FRACTURE ${pct(c.fracture)}`, color(C.violet));
  const removed = c.removed_by.length > 0;
  let detail = "";
  if (c.m.name) detail += mono(up(c.m.name));
  if (c.level != null) detail += mono(`LV ${c.level}`);
  if (of) detail += mono(`OF ${of} TIERS ${open ? "▾" : "▸"}`, color(C.violet));
  if (fractured) detail += mono("FRACTURED", color(C.violet));
  if (desecrated) detail += mono("DESECRATED", color(C.amber));
  let row = `<div class="row click" data-action="open" data-arg="${key}"><div class="line">${mono(tier != null ? `T${tier}` : "T?", color(tier != null ? tierColor(tier, of) : C.dim) + ";width:22px;font-weight:700")}<div class="grow modtext" style="${removed ? color(C.warn) : ""}">${tinted(c.m.lines.join(" / "))}</div><div class="right-num">${right}</div></div><div class="wrap" style="padding-left:32px">${detail}</div>`;
  if (open && c.tiers) row += tierList(c.tiers, c.m.name, [], null);
  return row + `</div>`;
}

function own(number, group) {
  const title = group.kind === "prefix" ? "PREFIXES" : "SUFFIXES";
  const col = sideColor(group.kind);
  let list = group.current.map(currentRow).join("");
  if (!group.current.length) list = `<div style="padding:4px 6px">${mono(`NO ${title}`, color(C.muted))}</div>`;
  return section(number, title, `${group.used} OF ${group.max}`, col) + `<div class="list"><div class="sided" style="border-color:${col}">${list}</div></div>`;
}

function familyKey(f) {
  return JSON.stringify({ kind: f.kind, family: f.family });
}

function possibleRow(side, p) {
  const f = p.family;
  const key = `pos${side}:${f.family}`;
  const open = state.open.has(key);
  const label = chanceLabel(p.chance);
  let right = "";
  if (label) right = `<span class="serif chance" style="color:${label === "?" ? C.dim : C.lime}">${esc(label)}</span>`;
  else for (const [c, ch] of p.chances_by) { const l = chanceLabel(ch); if (l) right += mono(`${short(c)} ${l}`, color(C.lime)); }
  const tk = familyKey(f);
  const targeted = state.targets.includes(tk);
  let detail = `<span class="targetchip ${targeted ? "on" : ""}" data-action="target" data-arg="${esc(tk)}">${mono(targeted ? "★ TARGET" : "☆ TARGET")}</span>`;
  detail += mono(span(f.tiers), color(C.text));
  const best = f.tiers[0], worst = f.tiers[f.tiers.length - 1];
  if (best && worst) detail += mono(best.level === worst.level ? `LV ${best.level}` : `LV ${worst.level}–${best.level}`);
  if (f.abyssal) detail += mono(`◆ ${up(f.lord ?? "ABYSSAL")}`, color(C.amber));
  if (p.by.length > 1 || (p.by.length === 1 && state.currencies.length > 1)) detail += mono(`BY ${p.by.map(([c]) => short(c)).join("·")}`, color(C.violet));
  detail += mono(open ? "▾" : "▸", color(C.violet));
  let row = `<div class="row click" data-action="open" data-arg="${esc(key)}"><div class="line"><div class="grow modtext">${tinted(oneLine(familyText(f)))}</div><div class="right-num">${right}</div></div><div class="wrap" style="padding-left:4px">${detail}</div>`;
  if (open) {
    const odds = p.chance
      ? [[null, p.chance, f.tiers]]
      : p.chances_by.map(([c, ch]) => { const by = p.by.find(([x]) => x === c); return by && ch ? [c, ch, by[1]] : null; }).filter(Boolean);
    row += tierList(f.all_tiers, null, odds, f.tiers);
    if (p.by.length > 1) for (const [c, tiers] of p.by) row += `<div style="padding-left:30px">${mono(`${up(cur(c)?.name)}: ${span(tiers)}`)}</div>`;
  }
  return row + `</div>`;
}

function canAdd(number, side, group) {
  const sideName = group.kind === "prefix" ? "PREFIX" : "SUFFIX";
  const col = sideColor(group.kind);
  if (!group.possible) {
    return section(number, sideName, `${group.used} OF ${group.max}`, col) + `<div style="padding:4px 22px">${mono("NOTHING THE TICKED CURRENCIES CAN ADD HERE", color(C.muted))}</div>`;
  }
  let out = section(number, `${sideName} · ${group.title}`, `${group.possible.length} MODIFIERS`, col);
  if (group.destructive) out += `<div style="padding:0 22px 4px">${mono("REPLACES ONE OF YOUR MODIFIERS", color(C.warn))}</div>`;
  return out + `<div class="list"><div class="sided" style="border-color:${col}">${group.possible.map((p) => possibleRow(side, p)).join("")}</div></div>`;
}

function currencies() {
  if (!info.base_name) return "";
  let chips = "";
  for (const c of info.currencies) {
    const ticked = state.currencies.some(([x]) => x === c.id);
    const usable = !c.error;
    const outcome = shown?.picked.find((p) => p.currency === c.id)?.outcome;
    const cls = ["chip", ticked && usable ? "lit" : "", ticked && !usable ? "warn" : "", !ticked && !usable ? "off" : ""].join(" ");
    chips += `<button class="btn ${cls}" data-action="currency" data-arg="${c.id}" title="${esc(c.error ?? c.effect)}">${icon(currencyIcon(c.id, gradeOf(c.id), outcome), 22, 22, !usable)}${esc(c.short)}</button>`;
  }
  let blocks = "";
  for (const picked of shown?.picked ?? []) {
    const c = cur(picked.currency);
    const out = picked.outcome;
    let title = `<div class="wrap" style="gap:4px">${icon(currencyIcon(c.id, picked.grade, out), 26)}${mono(up(c.name), color(C.text) + ";font-weight:700;margin-right:4px")}`;
    if (c.grades.length > 1) {
      for (const g of c.grades) {
        const named = (c.id === "Reforge" || c.id === "Desecrate") && g.items.length;
        const label = named ? g.items.join(" / ") : g.label;
        title += `<button class="btn tall ${picked.grade === g.grade ? "lit" : ""}" data-action="grade" data-arg="${c.id}|${g.grade}">${g.items[0] ? icon(g.items[0], 20) : ""}${esc(up(label))}</button>`;
      }
    }
    title += `</div>`;
    let block = title;
    const def = c.grades.find((g) => g.grade === picked.grade);
    const limits = [];
    if (def?.min_level > 0) limits.push(`MODIFIERS OF LEVEL ${def.min_level}+`);
    if (def?.max_item_level != null) limits.push(`ITEMS UP TO LEVEL ${def.max_item_level}`);
    if (def?.tip) limits.push(up(def.tip));
    block += mono(limits.length ? limits.join(" · ") : up(c.effect));
    if (c.omens.length) {
      block += `<div class="wrap" style="gap:4px">`;
      for (const [name] of c.omens) {
        const on = state.omens.includes(name);
        block += `<button class="btn tall ${on ? "amber" : ""}" data-action="omen" data-arg="${esc(name)}">${icon(name, 20)}${esc(up(name.replace(/^Omen of /, "")))}</button>`;
      }
      block += `</div>`;
      for (const [name, effect] of c.omens.filter(([n]) => state.omens.includes(n))) {
        block += `<div style="font-size:12px;line-height:15px;color:${C.amber}">${esc(name.replace(/^Omen of /, ""))}: ${esc(effect)}</div>`;
      }
    }
    const line = (text, col) => `<div style="font-size:13px;line-height:16px;color:${col}">${esc(text)}</div>`;
    if (out.error) block += line(out.error, C.warn);
    if (out.bone) block += `<div class="wrap" style="gap:6px">${icon(out.bone, 22)}${mono(`USE A ${up(out.bone)}`, color(C.amber))}</div>`;
    if (out.materials?.length) block += `<div class="wrap" style="gap:6px">${out.materials.map((m) => icon(m, 22)).join("")}${mono(`USE ${up(out.materials.join(" or "))}`, color(C.amber))}</div>`;
    if (out.info) block += line(out.info, C.text);
    if (out.uniques?.length) block += `<div class="uniques">${out.uniques.map((u) => `<div>${icon(u, 24)}${esc(u)}</div>`).join("")}</div>`;
    if (out.removal) block += line(out.removal, C.warn);
    if (out.note) block += line(out.note, C.dim);
    blocks += `<div class="block ${out.error || out.destructive ? "bad" : ""}">${block}</div>`;
  }
  const note = state.currencies.length ? `${state.currencies.length} TICKED` : "NONE TICKED";
  let out = section("03", "CURRENCY", note) + `<div class="chips">${chips}</div>`;
  out += `<div class="wrap" style="gap:4px;padding:6px var(--pad) 0">${btn("BASIC ORBS", "basic", "")}${btn("NONE · ALL ODDS", "none", "")}</div>`;
  out += `<div class="blocks">${blocks}</div>`;
  if (shown?.none_applies) out += `<div style="padding:8px var(--pad) 0">${mono("NONE OF THE TICKED CURRENCIES WORKS ON THIS ITEM", color(C.warn))}</div>`;
  return out;
}

function notes() {
  return `<div style="padding:10px 22px 0;display:flex;flex-direction:column;gap:3px">${(shown?.chance_notes ?? []).map((n) => `<div style="font-size:12px;line-height:15px;color:${C.dim}">${esc(n)}</div>`).join("")}</div>`;
}

function targets(odds) {
  if (!state.targets.length) return "";
  const all = (shown?.groups ?? []).flatMap((g) => g.possible ?? []);
  let list = "";
  for (const tk of state.targets) {
    const key = JSON.parse(tk);
    const p = all.find((x) => x.family.kind === key.kind && x.family.family === key.family);
    list += `<div class="row click" data-action="target" data-arg="${esc(tk)}" style="flex-direction:row;align-items:center;gap:8px;border-bottom:none;border-left:2px solid ${sideColor(key.kind)}">${mono("★", color(C.amber))}<div class="grow small">${tinted(p ? oneLine(familyText(p.family)) : "(not possible with what is ticked)")}</div>${mono("✕")}</div>`;
  }
  let rows = "";
  if (!odds.length) rows = mono("NO TICKED CURRENCY CAN ADD THESE", color(C.warn));
  const many = state.targets.length > 1;
  for (const o of odds) {
    let line = `<div class="wrap" style="gap:10px">${icon(currencyIcon(o.currency, gradeOf(o.currency)), 26)}${mono(cur(o.currency)?.short, color(C.text) + ";font-weight:700;width:80px")}<span class="serif" style="font-size:24px">${pct(o.per_use)}</span>${mono(many ? "ONE OF THEM PER USE" : "PER USE")}`;
    if (o.uses != null && isFinite(o.uses) && o.per_use > 0) line += mono(`≈ ${Math.max(1, Math.ceil(o.uses))} USES`, color(C.amber));
    line += `</div>`;
    if (o.all_in_a_row != null) {
      const n = state.targets.length;
      line += `<div class="wrap" style="padding-left:36px"><span class="serif" style="font-size:18px">${pct(o.all_in_a_row)}</span>${mono(`ALL ${n} IN THE NEXT ${n} USES`)}${o.all_in_a_row > 0 ? mono(`· 1 IN ${Math.round(1 / o.all_in_a_row)}`, color(C.amber)) : ""}</div>`;
    }
    if (o.no_room) line += `<div style="padding-left:36px">${mono("NOT ENOUGH FREE SLOTS FOR THEM ALL", color(C.warn))}</div>`;
    if (o.partial) line += `<div style="padding-left:36px">${mono("SOME WEIGHTS UNKNOWN: ROUGH")}</div>`;
    rows += `<div style="display:flex;flex-direction:column;gap:2px">${line}</div>`;
  }
  return `<div style="padding-bottom:6px">${section("★", "TARGETS", `${state.targets.length} PICKED`, C.amber)}<div class="list" style="gap:2px">${list}</div><div style="padding:8px var(--pad) 0;display:flex;flex-direction:column;gap:6px">${rows}</div><div style="padding:8px var(--pad) 0">${btn("CLEAR TARGETS", "clear-targets", "")}</div></div>`;
}

function extras() {
  if (!shown?.enchants?.length) return "";
  const list = shown.enchants.map((f) => `<div class="row" style="flex-direction:row;gap:10px"><div class="grow small">${tinted(oneLine(familyText(f)))}</div>${mono(span(f.tiers))}</div>`).join("");
  return section("06", "VAAL ENCHANTMENTS", `${shown.enchants.length} POSSIBLE`) + `<div class="list">${list}</div>`;
}

const TIER_LABEL = { lesser: "LESSER", normal: "ESSENCE", greater: "GREATER", perfect: "PERFECT", corrupted: "CORRUPTED" };

function essences() {
  const families = [...info.essences].sort((a, b) => a.tiers.every((t) => t.why_not) - b.tiers.every((t) => t.why_not));
  if (!families.length) return "";
  const all = families.flatMap((f) => f.tiers);
  const usable = all.filter((t) => !t.why_not).length;
  const reasons = [...new Set(all.map((t) => t.why_not).filter(Boolean))];
  let list = "";
  for (const f of families) {
    const top = f.tiers[f.tiers.length - 1]?.option.name;
    const kind = f.tiers.find((t) => t.option.kind)?.option.kind;
    let block = `<div class="wrap" style="gap:8px">${icon(top, 26)}<span class="grow" style="font-size:14px;color:${C.amber}">Essence of ${esc(f.name)}</span>${kind ? mono(up(kind), color(sideColor(kind))) : ""}</div>`;
    for (const t of f.tiers) {
      const off = !!t.why_not;
      block += `<div class="wrap ${off ? "dimmed" : ""}" style="gap:8px;padding-left:4px;flex-wrap:nowrap">${icon(t.option.name, 18)}${mono(TIER_LABEL[t.option.tier] ?? up(t.option.tier), color(off ? C.muted : C.violet) + ";width:70px;flex:none")}<span class="grow small">${tinted(t.option.text)}</span></div>`;
    }
    list += `<div class="row">${block}</div>`;
  }
  let out = section("07", "ESSENCES", `${usable} OF ${all.length} USABLE NOW`);
  if (reasons.length) out += `<div style="padding:0 var(--pad) 4px">${mono(`DIMMED: ${up(reasons.join(" · "))}`)}</div>`;
  return out + `<div class="list">${list}</div>`;
}

function fitOf(fit) {
  if ("Yes" in fit) return { kind: "Yes", why: fit.Yes };
  if ("Maybe" in fit) return { kind: "Maybe", why: fit.Maybe };
  return { kind: "NotNow", why: fit.NotNow };
}

function otherCurrencies() {
  if (!info.other.length) return "";
  const uses = info.other.map((u) => ({ ...u, f: fitOf(u.fit) }));
  const usable = uses.filter((u) => u.f.kind !== "NotNow").length;
  const folded = uses.length - usable;
  const all = state.open.has("other-all");
  let list = "";
  for (const u of uses.filter((u) => all || u.f.kind !== "NotNow")) {
    const off = u.f.kind === "NotNow";
    const col = { Yes: C.violet, Maybe: C.dim, NotNow: C.warn }[u.f.kind];
    list += `<div class="row" style="flex-direction:row;gap:10px;${off ? "opacity:0.55" : ""}">${icon(u.currency.name, 30)}<div class="grow" style="display:flex;flex-direction:column;gap:2px"><div style="font-size:14px;color:${off ? C.muted : C.amber}">${esc(u.currency.name)}</div><div class="small">${tinted(prose(u.currency.text))}</div>${u.f.why ? `<div style="font-size:12px;line-height:15px;color:${col}">${esc(u.f.why)}</div>` : ""}</div></div>`;
  }
  let out = section("08", "OTHER CURRENCY", `${usable} USABLE`) + `<div class="list">${list}</div>`;
  if (folded) out += `<div style="padding:6px var(--pad) 0">${btn(all ? "HIDE THE ONES THAT DON'T WORK NOW" : `${folded} MORE FOR THIS KIND OF ITEM, NOT USABLE NOW`, "open", "other-all", all ? "lit" : "")}</div>`;
  return out;
}

function socketables() {
  if (!info.augments.length) return "";
  const kinds = [...new Set(info.augments.map((u) => u.augment.kind))];
  const kind = kinds.includes(state.augmentKind) ? state.augmentKind : kinds[0];
  const bar = kinds.map((k) => btn(`${up(k)} · ${info.augments.filter((u) => u.augment.kind === k).length}`, "augment-kind", k, k === kind ? "lit" : "")).join("");
  let list = "";
  for (const u of info.augments.filter((u) => u.augment.kind === kind)) {
    const meta = [`LV ${u.augment.level}`];
    if (u.augment.limit) meta.push(up(u.augment.limit));
    list += `<div class="row" style="flex-direction:row;align-items:center;gap:10px">${icon(u.augment.name, 28)}<div style="width:150px;display:flex;flex-direction:column"><span style="font-size:13px;color:${C.amber}">${esc(u.augment.name)}</span>${mono(meta.join(" · "))}</div><div class="grow" style="display:flex;flex-direction:column"><div class="small">${tinted(prose(u.text))}</div>${u.bonded ? `<div style="font-size:12px;line-height:15px;color:${C.dim}">${tinted(`Bonded: ${prose(u.bonded)}`)}</div>` : ""}</div></div>`;
  }
  const s = info.item.sockets;
  return section("09", "SOCKETABLES", s > 0 ? `${s} SOCKET${s === 1 ? "" : "S"}` : "NO SOCKETS YET") + `<div class="wrap" style="gap:4px;padding:0 var(--pad) 6px">${bar}</div><div class="list">${list}</div>`;
}

// ---- drawing and state -----------------------------------------------------------------------

function choice() {
  return JSON.stringify({ currencies: state.currencies, omens: state.omens, targets: state.targets.map((t) => JSON.parse(t)) });
}

function render() {
  if (!craft) return landing();
  shown = JSON.parse(craft.show(choice()));
  const odds = state.targets.length ? JSON.parse(craft.odds(choice())) : [];
  let left = hero();
  for (const [side, g] of shown.groups.entries()) left += own(side === 0 ? "01" : "02", g);
  left += currencies() + notes();
  let right = targets(odds);
  for (const [side, g] of shown.groups.entries()) right += canAdd(side === 0 ? "04" : "05", side, g);
  right += extras() + essences() + otherCurrencies() + socketables();
  const scroll = [...document.querySelectorAll(".col")].map((c) => c.scrollTop);
  $main.innerHTML = `<div class="col left">${left}</div><div class="col right">${right}</div>`;
  document.querySelectorAll(".col").forEach((c, i) => (c.scrollTop = scroll[i] ?? 0));
}

function landing() {
  $main.innerHTML = `<div class="landing">
    ${state.error ? mono(`NOT AN ITEM: ${up(state.error)}`, color(C.warn)) : mono("HOVER AN ITEM IN GAME, PRESS CTRL+ALT+B IN EXILUATOR")}
    <div class="grotesk">OR PASTE AN ITEM</div>
    <div class="small">Copy it in game with <b>Ctrl+Alt+C</b> (the advanced copy, so each modifier's kind and tier are known), then paste it here.</div>
    <textarea id="paste" placeholder="Item Class: Rings&#10;Rarity: Rare&#10;..."></textarea>
    <div>${btn("CHECK THIS ITEM", "paste", "", "lit")}</div>
  </div>`;
  document.getElementById("paste").addEventListener("paste", (e) => {
    const text = e.clipboardData?.getData("text");
    if (text) { e.preventDefault(); openItem(text, true); }
  });
}

async function openItem(text, push) {
  try {
    craft?.free();
    craft = new Craft(text);
    info = JSON.parse(craft.info());
    state = { currencies: info.default_selection, omens: [], targets: [], open: new Set(), augmentKind: null, error: null };
    if (push) history.replaceState(null, "", `#i=${await pack(text)}`);
    document.title = `${info.item.name ?? info.base_name ?? info.item.base_type} · Exiluator craft check`;
  } catch (e) {
    craft = null;
    state.error = e?.message ?? String(e);
  }
  render();
}

function toast(text) {
  const t = Object.assign(document.createElement("div"), { className: "toast", textContent: text });
  document.body.append(t);
  setTimeout(() => t.remove(), 1600);
}

document.addEventListener("click", async (e) => {
  const el = e.target.closest("[data-action]");
  if (!el) return;
  e.stopPropagation();
  const arg = el.dataset.arg;
  switch (el.dataset.action) {
    case "open":
      state.open.has(arg) ? state.open.delete(arg) : state.open.add(arg);
      break;
    case "currency": {
      const at = state.currencies.findIndex(([c]) => c === arg);
      if (at >= 0) state.currencies.splice(at, 1);
      else state.currencies.push([arg, cur(arg).default_grade]);
      break;
    }
    case "grade": {
      const [c, g] = arg.split("|");
      const entry = state.currencies.find(([x]) => x === c);
      entry ? (entry[1] = g) : state.currencies.push([c, g]);
      break;
    }
    case "omen":
      state.omens = state.omens.includes(arg) ? state.omens.filter((o) => o !== arg) : [...state.omens, arg];
      break;
    case "target":
      state.targets = state.targets.includes(arg) ? state.targets.filter((t) => t !== arg) : [...state.targets, arg];
      break;
    case "clear-targets":
      state.targets = [];
      break;
    case "basic":
      state.currencies = info.default_selection;
      state.omens = [];
      break;
    case "none":
      state.currencies = [];
      state.omens = [];
      break;
    case "augment-kind":
      state.augmentKind = arg;
      break;
    case "new-item":
      craft?.free();
      craft = null;
      state.error = null;
      history.replaceState(null, "", location.pathname);
      document.title = "Exiluator · Craft check";
      break;
    case "copy-link":
      await navigator.clipboard.writeText(location.href);
      toast(craft ? "LINK COPIED" : "NO ITEM YET");
      return;
    case "paste": {
      const text = document.getElementById("paste")?.value;
      if (text?.trim()) return openItem(text, true);
      return;
    }
  }
  render();
});

async function fromAddress() {
  const code = itemCode();
  if (!code) { craft = null; return render(); }
  try {
    await openItem(await unpack(code), false);
  } catch {
    craft = null;
    state.error = "the link is damaged";
    render();
  }
}

window.addEventListener("hashchange", fromAddress);

await init();
icons = await fetch("icons/index.json").then((r) => r.json()).catch(() => ({}));
const v = JSON.parse(data_version());
document.getElementById("version").textContent = v.game ? `POE2 ${v.game} · DATA ${v.date}` : "";
await fromAddress();
