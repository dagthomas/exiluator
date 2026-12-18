//! `parser/modifiers.ts` and `parser/calc-q20.ts`.
use crate::common::{EXPLICIT_MOD_TYPES, item_is_modifiable, one_of, ty};
use crate::js::{Js, R, js_max, js_sign, pow10};
use crate::{jsobj, obj};

fn types_can_be_grouped(a: &Js, b: &Js) -> bool {
    a.seq(b) || (one_of(a, EXPLICIT_MOD_TYPES) && one_of(b, EXPLICIT_MOD_TYPES))
}

fn incr_roll(value: f64, p: f64, dp: f64) -> f64 {
    let res = value + (value * p) / 100.0;
    let rounding = pow10(dp);
    ((res + f64::EPSILON) * rounding).trunc() / rounding
}

/// `applyIncr(mod.info, parsed)` of `advanced-mod-desc.ts`: the stat with its roll scaled, or `null`.
fn apply_incr(info: &Js, parsed: &Js) -> R<Js> {
    let roll_incr = info.get("rollIncr")?;
    let roll = parsed.get("roll")?;
    if !roll_incr.truthy() || !roll.truthy() || roll.get("unscalable")?.truthy() {
        return Ok(Js::Null);
    }
    let dp = roll.get("dp")?;
    let places = if dp.truthy() { 2.0 } else { 0.0 };
    let p = roll_incr.num();
    Ok(jsobj! {
        "stat" => parsed.get("stat")?,
        "translation" => parsed.get("translation")?,
        "roll" => jsobj! {
            "unscalable" => roll.get("unscalable")?,
            "dp" => dp,
            "value" => incr_roll(roll.get("value")?.num(), p, places),
            "min" => incr_roll(roll.get("min")?.num(), p, places),
            "max" => incr_roll(roll.get("max")?.num(), p, places),
        },
    })
}

fn is_multi_stat(stat_ref: &Js) -> bool {
    stat_ref.is("Allocates #") || stat_ref.is("Legacy of #")
}

/// `sumStatsByModType(mods)`.
pub fn sum_stats_by_mod_type(mods: &Js) -> R<Vec<Js>> {
    let mods = match mods {
        Js::Arr(list) => list.as_slice(),
        _ => return Err("TypeError: mods is not iterable".to_string()),
    };
    let mut out: Vec<Js> = Vec::new();
    for mod_a in mods {
        let stats_a = match mod_a.get("stats")? {
            Js::Arr(list) => list,
            _ => return Err("TypeError: modA.stats is not iterable".to_string()),
        };
        let type_a = mod_a.path(&["info", "type"])?;
        for stat_a in stats_a.iter() {
            let ref_a = stat_a.path(&["stat", "ref"])?;
            let string_a = || stat_a.path(&["translation", "string"]);

            let mut already = false;
            for merged in &out {
                if !merged.path(&["stat", "ref"])?.seq(&ref_a) {
                    continue;
                }
                if !types_can_be_grouped(&merged.get("type")?, &type_a) {
                    continue;
                }
                if !is_multi_stat(&ref_a) {
                    already = true;
                    break;
                }
                let mut same_string = false;
                for src in merged.get("sources")?.list("merged.sources", "some")? {
                    if src
                        .path(&["stat", "translation", "string"])?
                        .seq(&string_a()?)
                    {
                        same_string = true;
                        break;
                    }
                }
                if same_string {
                    already = true;
                    break;
                }
            }
            if already {
                continue;
            }

            let mut has_fractured = false;
            let mut sources: Vec<Js> = Vec::new();
            for mod_b in mods {
                let type_b = mod_b.path(&["info", "type"])?;
                if !types_can_be_grouped(&type_b, &type_a) {
                    continue;
                }
                let mut target = Js::Undef;
                for stat_b in mod_b.get("stats")?.list("modB.stats", "find")? {
                    if stat_b.path(&["stat", "ref"])?.seq(&ref_a)
                        && (!is_multi_stat(&ref_a)
                            || stat_b.path(&["translation", "string"])?.seq(&string_a()?))
                    {
                        target = stat_b.clone();
                        break;
                    }
                }
                if !target.truthy() {
                    continue;
                }
                if type_b.is(ty::FRACTURED) {
                    has_fractured = true;
                }
                let roll = apply_incr(&mod_b.get("info")?, &target)?
                    .or_nullish(target.clone())
                    .get("roll")?;
                let contributes = if roll.truthy() {
                    jsobj! {
                        "value" => roll.get("value")?,
                        "min" => roll.get("min")?,
                        "max" => roll.get("max")?,
                        "option" => roll.get("option")?,
                    }
                } else {
                    roll
                };
                sources.push(jsobj! {
                    "modifier" => mod_b.clone(),
                    "stat" => target,
                    "contributes" => contributes,
                });
            }

            out.push(jsobj! {
                "stat" => stat_a.get("stat")?,
                "type" => if has_fractured { Js::from(ty::FRACTURED) } else { type_a.clone() },
                "sources" => sources,
            });
        }
    }
    Ok(out)
}

/// `statSourcesTotal(sources, mode)` for the modes "sum" and "max".
pub fn stat_sources_total(sources: &Js, max_mode: bool) -> R<Js> {
    let combine = |a: f64, b: f64| if max_mode { js_max(a, b) } else { a + b };
    if sources.get("length")?.is_num(1.0) {
        return sources.at(0)?.get("contributes");
    }
    let (mut value, mut min, mut max) = (0.0, 0.0, 0.0);
    let mut option = Js::Undef;
    for source in sources.list("sources", "reduce")? {
        let contributes = source.get("contributes")?.or_nullish(jsobj! {
            "value" => 1.0, "min" => 1.0, "max" => 1.0,
        });
        value = combine(value, contributes.get("value")?.num());
        min = combine(min, contributes.get("min")?.num());
        max = combine(max, contributes.get("max")?.num());
        option = contributes.get("option")?;
    }
    Ok(jsobj! { "value" => value, "min" => min, "max" => max, "option" => option })
}

pub struct Translation {
    pub string: Js,
    pub negate: Js,
}

/// `calc.stat.dp || calc.sources.some((s) => s.stat.stat.ref === calc.stat.ref && s.stat.roll!.dp)`.
pub fn calc_dp(calc: &Js) -> R<Js> {
    let stat = calc.get("stat")?;
    let dp = stat.get("dp")?;
    if dp.truthy() {
        return Ok(dp);
    }
    for s in calc.get("sources")?.list("calc.sources", "some")? {
        if s.path(&["stat", "stat", "ref"])?.seq(&stat.get("ref")?)
            && s.path(&["stat", "roll"])?.get("dp")?.truthy()
        {
            return Ok(Js::Bool(true));
        }
    }
    Ok(Js::Bool(false))
}

/// `translateStatWithRoll(calc, roll)`. The `dp` it also returns is not used by the filter code,
/// but is evaluated here as well since it can throw.
pub fn translate_stat_with_roll(calc: &Js, roll: &Js) -> R<Translation> {
    let stat = calc.get("stat")?;
    if stat.is_nullish() {
        return Err(format!(
            "TypeError: Cannot destructure property 'matchers' of 'calc.stat' as it is {}.",
            stat.to_js_string()
        ));
    }
    let matchers_js = stat.get("matchers")?;
    let matchers = matchers_js.list("matchers", "find")?;
    let find = |pred: &dyn Fn(&Js) -> R<bool>| -> R<Js> {
        for m in matchers {
            if pred(m)? {
                return Ok(m.clone());
            }
        }
        Ok(Js::Undef)
    };
    let no_value = |m: &Js| -> R<bool> { Ok(m.get("value")?.is_nullish()) };

    let translation = if !roll.truthy() {
        find(&no_value)?.or_nullish(matchers_js.at(0)?)
    } else {
        let option = roll.get("option")?;
        let value = roll.get("value")?;
        let mut found = if option.truthy() {
            find(&|m| Ok(m.get("value")?.seq(&option)))?
        } else {
            find(&|m| Ok(m.get("value")?.seq(&value)))?
        };
        if !found.truthy() {
            let same_sign = js_sign(roll.get("min")?.num()) == js_sign(roll.get("max")?.num());
            found = if same_sign {
                let negative = roll.get("value")?.num() < 0.0;
                find(&|m| Ok(no_value(m)? && m.get("negate")?.truthy() == negative))?
            } else {
                find(&|m| Ok(no_value(m)? && !m.get("negate")?.truthy()))?
            };
        }
        if !found.truthy() {
            found = find(&no_value)?.or_nullish(jsobj! {
                "string" => format!("BUG_STAT_ID: {}", stat.get("ref")?.to_js_string()),
            });
        }
        found
    };

    if roll.truthy() {
        calc_dp(calc)?;
    }

    Ok(Translation {
        string: translation.get("string")?,
        negate: translation.get("negate")?.or(Js::Bool(false)),
    })
}

#[derive(Clone, Copy, Default)]
pub struct Roll {
    pub value: f64,
    pub min: f64,
    pub max: f64,
}

impl Roll {
    pub fn to_js(self) -> Js {
        jsobj! { "value" => self.value, "min" => self.min, "max" => self.max }
    }
}

pub struct StatRefs {
    pub flat: &'static [&'static str],
    pub incr: &'static [&'static str],
}

pub const QUALITY_ARMOUR: StatRefs = StatRefs {
    flat: &["# to Armour"],
    incr: &[
        "#% increased Armour",
        "#% increased Armour and Energy Shield",
        "#% increased Armour and Evasion",
        "#% increased Armour, Evasion and Energy Shield",
    ],
};
pub const QUALITY_EVASION: StatRefs = StatRefs {
    flat: &["# to Evasion Rating"],
    incr: &[
        "#% increased Evasion Rating",
        "#% increased Armour and Evasion",
        "#% increased Evasion and Energy Shield",
        "#% increased Armour, Evasion and Energy Shield",
    ],
};
pub const QUALITY_ENERGY_SHIELD: StatRefs = StatRefs {
    flat: &["# to maximum Energy Shield"],
    incr: &[
        "#% increased Energy Shield",
        "#% increased Armour and Energy Shield",
        "#% increased Evasion and Energy Shield",
        "#% increased Armour, Evasion and Energy Shield",
    ],
};
pub const QUALITY_PHYSICAL_DAMAGE: StatRefs = StatRefs {
    flat: &["Adds # to # Physical Damage"],
    incr: &["#% increased Physical Damage"],
};
pub const QUALITY_WARD: StatRefs = StatRefs {
    flat: &["# to maximum Runic Ward"],
    incr: &["#% increased Runic Ward"],
};

pub struct PropBounds {
    pub roll: Roll,
    pub sources: Vec<Js>,
}

fn calc_flat(total: f64, incr_pct: f64, more_pct: f64, inverted: bool) -> f64 {
    if inverted {
        return calc_increased(total, incr_pct, more_pct, false);
    }
    total / (1.0 + more_pct / 100.0) / (1.0 + incr_pct / 100.0)
}

fn calc_increased(flat: f64, incr_pct: f64, more_pct: f64, inverted: bool) -> f64 {
    if inverted {
        return calc_flat(flat, incr_pct, more_pct, false);
    }
    flat * (1.0 + incr_pct / 100.0) * (1.0 + more_pct / 100.0)
}

fn calc_prop_base(refs: &StatRefs, item: &Js) -> R<(Roll, Roll, Vec<Js>)> {
    let mut incr = Roll::default();
    let mut flat = Roll::default();
    let mut sources = Vec::new();

    let stats = match item.get("statsByType")? {
        Js::Arr(list) => list,
        _ => return Err("TypeError: item.statsByType is not iterable".to_string()),
    };
    for calc in stats.iter() {
        let stat_ref = calc.path(&["stat", "ref"])?;
        let total = if one_of(&stat_ref, refs.flat) {
            &mut flat
        } else if one_of(&stat_ref, refs.incr) {
            &mut incr
        } else {
            continue;
        };
        let calc_sources = calc.get("sources")?;
        let roll = stat_sources_total(&calc_sources, false)?;
        total.value += roll.get("value")?.num();
        total.min += roll.get("min")?.num();
        total.max += roll.get("max")?.num();
        match &calc_sources {
            Js::Arr(list) => sources.extend(list.iter().cloned()),
            _ => {
                return Err(
                    "TypeError: Spread syntax requires ...iterable[Symbol.iterator] to be a function"
                        .to_string(),
                );
            }
        }
    }
    Ok((incr, flat, sources))
}

/// `{ ...source, contributes }`.
fn with_contributes(source: &Js, contributes: Js) -> Js {
    let mut copy = match source {
        Js::Obj(o) => (**o).clone(),
        _ => obj! {},
    };
    copy.insert("contributes".to_string(), contributes);
    Js::from(copy)
}

/// A default parameter: `undefined` gives the default, anything else its number.
fn or_default(value: &Js, default: f64) -> f64 {
    if value.is_undef() {
        default
    } else {
        value.num()
    }
}

pub fn prop_at_20_quality(total: f64, refs: &StatRefs, item: &Js) -> R<PropBounds> {
    let (incr, flat, sources) = calc_prop_base(refs, item)?;
    let item_quality = item.get("quality")?;
    let base = calc_flat(total, incr.value, or_default(&item_quality, 0.0), false) - flat.value;
    let quality_or_zero = item_quality.or_nullish(Js::Num(0.0)).num();
    let quality = if item_is_modifiable(item)?.truthy() {
        js_max(20.0, quality_or_zero)
    } else {
        quality_or_zero
    };
    Ok(PropBounds {
        roll: Roll {
            value: calc_increased(base + flat.value, incr.value, quality, false),
            min: calc_increased(base + flat.min, incr.min, quality, false),
            max: calc_increased(base + flat.max, incr.max, quality, false),
        },
        sources: sources
            .iter()
            .map(|s| with_contributes(s, Js::Undef))
            .collect(),
    })
}

pub fn calc_prop_bounds(total: f64, refs: &StatRefs, item: &Js, inverted: bool) -> R<PropBounds> {
    let (incr, flat, sources) = calc_prop_base(refs, item)?;
    let base = calc_flat(total, incr.value, 0.0, inverted) - flat.value;
    let roll = Roll {
        value: calc_increased(base + flat.value, incr.value, 0.0, inverted),
        min: calc_increased(base + flat.min, incr.min, 0.0, inverted),
        max: calc_increased(base + flat.max, incr.max, 0.0, inverted),
    };
    let sources = if !refs.incr.is_empty() && !refs.flat.is_empty() {
        sources
            .iter()
            .map(|s| with_contributes(s, Js::Undef))
            .collect()
    } else if !refs.incr.is_empty() {
        let mut out = Vec::with_capacity(sources.len());
        for s in &sources {
            let c = s.get("contributes")?;
            out.push(with_contributes(
                s,
                jsobj! {
                    "value" => (base * c.get("value")?.num()) / 100.0,
                    "min" => (base * c.get("min")?.num()) / 100.0,
                    "max" => (base * c.get("max")?.num()) / 100.0,
                },
            ));
        }
        out
    } else {
        sources
    };
    Ok(PropBounds { roll, sources })
}
