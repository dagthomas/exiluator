//! `filters/pseudo/index.ts`.
use crate::common::{F, Method, fget, froll, fset, percent_roll, round_roll, ty};
use crate::js::{Js, R, js_max, js_min};
use crate::jsobj;
use crate::stat_filters::{Ctx, calculated_stat_to_filter};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
enum Element {
    Fire,
    Cold,
    Lightning,
}
use Element::{Cold, Fire, Lightning};

struct ResistanceInfo {
    stat_ref: &'static str,
    elements: &'static [Element],
    chaos: bool,
}

const RESISTANCES_INFO: &[ResistanceInfo] = &[
    ResistanceInfo {
        stat_ref: "#% to All Resistances",
        elements: &[Fire, Cold, Lightning],
        chaos: true,
    },
    ResistanceInfo {
        stat_ref: "#% to all Elemental Resistances",
        elements: &[Fire, Cold, Lightning],
        chaos: false,
    },
    ResistanceInfo {
        stat_ref: "#% to Fire Resistance",
        elements: &[Fire],
        chaos: false,
    },
    ResistanceInfo {
        stat_ref: "#% to Cold Resistance",
        elements: &[Cold],
        chaos: false,
    },
    ResistanceInfo {
        stat_ref: "#% to Lightning Resistance",
        elements: &[Lightning],
        chaos: false,
    },
    ResistanceInfo {
        stat_ref: "#% to Fire and Lightning Resistances",
        elements: &[Fire, Lightning],
        chaos: false,
    },
    ResistanceInfo {
        stat_ref: "#% to Fire and Cold Resistances",
        elements: &[Fire, Cold],
        chaos: false,
    },
    ResistanceInfo {
        stat_ref: "#% to Cold and Lightning Resistances",
        elements: &[Cold, Lightning],
        chaos: false,
    },
    ResistanceInfo {
        stat_ref: "#% to Chaos Resistance",
        elements: &[],
        chaos: true,
    },
    ResistanceInfo {
        stat_ref: "#% to Fire and Chaos Resistances",
        elements: &[Fire],
        chaos: true,
    },
    ResistanceInfo {
        stat_ref: "#% to Cold and Chaos Resistances",
        elements: &[Cold],
        chaos: true,
    },
    ResistanceInfo {
        stat_ref: "#% to Lightning and Chaos Resistances",
        elements: &[Lightning],
        chaos: true,
    },
];

#[derive(Clone, Copy, PartialEq)]
enum Attribute {
    Str,
    Dex,
    Int,
}
use Attribute::{Dex, Int, Str};

const ATTRIBUTES_INFO: &[(&str, &[Attribute])] = &[
    ("# to all Attributes", &[Str, Dex, Int]),
    ("# to Strength", &[Str]),
    ("# to Dexterity", &[Dex]),
    ("# to Intelligence", &[Int]),
    ("# to Strength and Intelligence", &[Str, Int]),
    ("# to Strength and Dexterity", &[Str, Dex]),
    ("# to Dexterity and Intelligence", &[Dex, Int]),
];

struct RuleStat {
    stat_ref: &'static str,
    multiplier: Option<f64>,
    required: bool,
}

fn plain(stat_ref: &'static str) -> RuleStat {
    RuleStat {
        stat_ref,
        multiplier: None,
        required: false,
    }
}

#[derive(Clone, Copy)]
enum Mutate {
    None,
    TotalAllRes,
    Chaos,
    MovementSpeed,
}

struct PseudoRule {
    group: Option<&'static str>,
    pseudo: &'static str,
    disabled: Option<bool>,
    stats: Vec<RuleStat>,
    mutate: Mutate,
}

fn rule(pseudo: &'static str, stats: Vec<RuleStat>) -> PseudoRule {
    PseudoRule {
        group: None,
        pseudo,
        disabled: None,
        stats,
        mutate: Mutate::None,
    }
}

fn resistances(pred: impl Fn(&ResistanceInfo) -> bool) -> Vec<RuleStat> {
    RESISTANCES_INFO
        .iter()
        .filter(|info| pred(info))
        .map(|info| plain(info.stat_ref))
        .collect()
}

fn attributes(attribute: Attribute, multiplier: Option<f64>) -> Vec<RuleStat> {
    ATTRIBUTES_INFO
        .iter()
        .filter(|(_, attributes)| attributes.contains(&attribute))
        .map(|(stat_ref, _)| RuleStat {
            stat_ref,
            multiplier,
            required: false,
        })
        .collect()
}

fn required_then(stat_ref: &'static str, mut rest: Vec<RuleStat>) -> Vec<RuleStat> {
    let mut stats = vec![RuleStat {
        stat_ref,
        multiplier: None,
        required: true,
    }];
    stats.append(&mut rest);
    stats
}

fn pseudo_rules() -> Vec<PseudoRule> {
    vec![
        PseudoRule {
            disabled: Some(true),
            group: Some("to_all_res"),
            mutate: Mutate::TotalAllRes,
            ..rule(
                "#% total to all Elemental Resistances",
                resistances(|info| !info.elements.is_empty()),
            )
        },
        PseudoRule {
            disabled: Some(false),
            ..rule(
                "#% total Elemental Resistance",
                RESISTANCES_INFO
                    .iter()
                    .filter(|info| !info.elements.is_empty())
                    .map(|info| RuleStat {
                        stat_ref: info.stat_ref,
                        multiplier: Some(info.elements.len() as f64),
                        required: false,
                    })
                    .collect(),
            )
        },
        PseudoRule {
            group: Some("to_x_ele_res"),
            ..rule(
                "#% total to Fire Resistance",
                resistances(|info| info.elements.contains(&Fire)),
            )
        },
        PseudoRule {
            group: Some("to_x_ele_res"),
            ..rule(
                "#% total to Cold Resistance",
                resistances(|info| info.elements.contains(&Cold)),
            )
        },
        PseudoRule {
            group: Some("to_x_ele_res"),
            ..rule(
                "#% total to Lightning Resistance",
                resistances(|info| info.elements.contains(&Lightning)),
            )
        },
        PseudoRule {
            mutate: Mutate::Chaos,
            ..rule(
                "#% total to Chaos Resistance",
                resistances(|info| info.chaos),
            )
        },
        PseudoRule {
            group: Some("to_all_attrs"),
            // NOTE: not including other sources from `ATTRIBUTES_INFO`
            ..rule(
                "+# total to all Attributes",
                vec![plain("# to all Attributes")],
            )
        },
        PseudoRule {
            group: Some("to_x_attr"),
            ..rule("+# total to Strength", attributes(Str, None))
        },
        PseudoRule {
            group: Some("to_x_attr"),
            ..rule("+# total to Dexterity", attributes(Dex, None))
        },
        PseudoRule {
            group: Some("to_x_attr"),
            ..rule("+# total to Intelligence", attributes(Int, None))
        },
        PseudoRule {
            disabled: Some(false),
            ..rule(
                "+# total maximum Life",
                required_then("# to maximum Life", attributes(Str, Some(2.0))),
            )
        },
        rule(
            "+# total maximum Mana",
            required_then("# to maximum Mana", attributes(Int, Some(2.0))),
        ),
        rule(
            "#% total increased maximum Energy Shield",
            vec![plain("#% increased maximum Energy Shield")],
        ),
        rule(
            "+# total maximum Energy Shield",
            vec![plain("# to maximum Energy Shield")], // global
        ),
        PseudoRule {
            mutate: Mutate::MovementSpeed,
            ..rule(
                "#% increased Movement Speed",
                vec![plain("#% increased Movement Speed")],
            )
        },
        PseudoRule {
            disabled: Some(false),
            ..rule(
                "# uses remaining",
                vec![
                    plain("Adds Irradiated to a Map \n# use remaining"),
                    plain("Adds Ritual Altars to a Map \n# use remaining"),
                    plain("Adds a Kalguuran Expedition to a Map \n# use remaining"),
                    plain("Adds a Mirror of Delirium to a Map \n# use remaining"),
                    plain("Adds an Otherworldy Breach to a Map \n# use remaining"),
                    plain("Empowers the Map Boss of a Map \n# use remaining"),
                    plain("Adds Abysses to a Map \n# use remaining"),
                ],
            )
        },
    ]
}

fn apply_mutate(mutate: Mutate, filter: &F) -> R<()> {
    let sources = fget(filter, "sources");
    let single = sources.get("length")?.is_num(1.0);
    match mutate {
        Mutate::None => {}
        Mutate::TotalAllRes => fset(filter, "hidden", "filters.hide_total_all_res"),
        Mutate::Chaos => {
            let augment_only = single && {
                let source_type = sources.at(0)?.path(&["modifier", "info", "type"])?;
                source_type.is(ty::AUGMENT) || source_type.is(ty::ADDED_AUGMENT)
            };
            if augment_only {
                fset(filter, "hidden", "filters.hide_crafted_chaos");
            } else {
                fset(filter, "disabled", false);
            }
        }
        Mutate::MovementSpeed => {
            if !single
                || !sources
                    .at(0)?
                    .path(&["modifier", "info", "type"])?
                    .is(ty::IMPLICIT)
            {
                fset(filter, "disabled", false);
            }
        }
    }
    Ok(())
}

type Groups = Vec<(&'static str, Vec<F>)>;

fn group<'a>(groups: &'a Groups, name: &str) -> Option<&'a Vec<F>> {
    groups.iter().find(|(n, _)| *n == name).map(|(_, f)| f)
}

fn includes(list: &[F], filter: &F) -> bool {
    list.iter().any(|f| Rc::ptr_eq(f, filter))
}

/// `filters.sort((a, b) => b.roll!.value - a.roll!.value)`.
fn sort_by_roll_desc(filters: &mut [F]) -> R<()> {
    if filters.len() < 2 {
        return Ok(());
    }
    let mut keyed = Vec::with_capacity(filters.len());
    for f in filters.iter() {
        keyed.push((froll(f, "value")?.num(), f.clone()));
    }
    keyed.sort_by(|(a, _), (b, _)| {
        let diff = b - a;
        if diff < 0.0 {
            std::cmp::Ordering::Less
        } else if diff > 0.0 {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    for (slot, (_, f)) in filters.iter_mut().zip(keyed) {
        *slot = f;
    }
    Ok(())
}

/// `filterPseudo(ctx)`.
pub fn filter_pseudo(ctx: &mut Ctx) -> R<()> {
    let rules = pseudo_rules();
    let mut filter_by_group: Groups = Vec::new();

    'rules: for rule in &rules {
        // filterPseudoSources
        let mut sources = Vec::new();
        for calc in &ctx.stats_by_type {
            let calc_sources = match calc.get("sources")? {
                Js::Arr(list) => list,
                _ => return Err("TypeError: calc.sources is not iterable".to_string()),
            };
            for source in calc_sources.iter() {
                let stat_ref = calc.path(&["stat", "ref"])?;
                let Some(info) = rule.stats.iter().find(|info| stat_ref.is(info.stat_ref)) else {
                    continue;
                };

                let multi = info.multiplier.unwrap_or(1.0);
                let contributes = source.get("contributes")?;
                let scaled = jsobj! {
                    "value" => contributes.get("value")?.num() * multi,
                    "min" => contributes.get("min")?.num() * multi,
                    "max" => contributes.get("max")?.num() * multi,
                };
                let mut copy = source.clone();
                copy.set("contributes", scaled)?;
                sources.push(copy);
            }
        }
        if sources.is_empty() {
            continue;
        }

        for stat in &rule.stats {
            if !stat.required {
                continue;
            }
            let mut present = false;
            for source in &sources {
                if source.path(&["stat", "stat", "ref"])?.is(stat.stat_ref) {
                    present = true;
                    break;
                }
            }
            if !present {
                continue 'rules;
            }
        }

        let calc = jsobj! {
            "stat" => ctx.data.pseudo_stat_by_ref(rule.pseudo)?,
            "type" => ty::PSEUDO,
            "sources" => sources,
        };
        let filter =
            calculated_stat_to_filter(ctx.data, &calc, ctx.search_in_range, &ctx.item, true)?;

        fset(&filter, "disabled", rule.disabled.unwrap_or(true));

        apply_mutate(rule.mutate, &filter)?;

        ctx.filters.push(filter.clone());

        if let Some(name) = rule.group {
            match filter_by_group.iter_mut().find(|(n, _)| *n == name) {
                Some((_, list)) => list.push(filter),
                None => filter_by_group.push((name, vec![filter])),
            }
        }
    }

    let mut kept = Vec::new();
    for m in &ctx.stats_by_type {
        let stat_ref = m.path(&["stat", "ref"])?;
        let used = rules
            .iter()
            .any(|rule| rule.stats.iter().any(|s| stat_ref.is(s.stat_ref)));
        if !used {
            kept.push(m.clone());
        }
    }
    ctx.stats_by_type = kept;

    if let Some((_, res_filters)) = filter_by_group
        .iter_mut()
        .find(|(n, _)| *n == "to_x_ele_res")
    {
        sort_by_roll_desc(res_filters)?;
        let roll_value = |f: Option<&F>| match f {
            Some(f) => fget(f, "roll").opt("value"),
            None => Js::Undef,
        };
        let max_filter = if roll_value(res_filters.first()).seq(&roll_value(res_filters.get(1))) {
            None
        } else {
            res_filters.first().cloned()
        };

        if let Some(max_filter) = &max_filter {
            fset(max_filter, "hidden", "filters.hide_ele_res");
        }

        ctx.filters.retain(|filter| {
            !includes(res_filters, filter)
                || max_filter.as_ref().is_some_and(|m| Rc::ptr_eq(m, filter))
        });
    }

    if let Some((_, attr_filters)) = filter_by_group.iter_mut().find(|(n, _)| *n == "to_x_attr") {
        sort_by_roll_desc(attr_filters)?;
    }
    if let Some(attr_filters) = group(&filter_by_group, "to_x_attr")
        && attr_filters.len() == 3
    {
        let to_all = group(&filter_by_group, "to_all_attrs");
        let values = attr_filters
            .iter()
            .map(|f| froll(f, "value"))
            .collect::<R<Vec<_>>>()?;
        let all_same = values.iter().all(|v| v.seq(&values[0]));
        if all_same && to_all.is_some() {
            ctx.filters.retain(|filter| !includes(attr_filters, filter));
        } else {
            if let Some(to_all) = to_all {
                ctx.filters.retain(|filter| !includes(to_all, filter));
            }

            if values[2].num() / values[0].num() < 0.3 {
                if values[1].seq(&values[2]) {
                    fset(&attr_filters[1], "hidden", "hide_attr_same_2nd_n_3rd");
                    fset(&attr_filters[2], "hidden", "hide_attr_same_2nd_n_3rd");
                } else {
                    fset(&attr_filters[2], "hidden", "hide_attr_smallest_total");
                }
            }
        }
    }

    if let Some(filters) = group(&filter_by_group, "to_all_res") {
        if filters.len() > 1 {
            return Err("Error: Multiple to_all_res filters".to_string());
        }
        let filter = filters[0].clone();

        // value, min, max
        let mut all = [0.0; 3];
        // fire, cold, lightning
        let mut elements = [[0.0; 3]; 3];

        let sources = fget(&filter, "sources");
        let sources = match &sources {
            Js::Arr(list) => list.as_slice(),
            _ => return Err("TypeError: filter.sources is not iterable".to_string()),
        };
        for source in sources {
            let stat_ref = source.path(&["stat", "stat", "ref"])?;
            // shouldn't skip any
            let Some(info) = RESISTANCES_INFO
                .iter()
                .find(|info| stat_ref.is(info.stat_ref))
            else {
                continue;
            };

            let contributes = source.get("contributes")?;
            let read = || -> R<[f64; 3]> {
                Ok([
                    contributes.get("value")?.num(),
                    contributes.get("min")?.num(),
                    contributes.get("max")?.num(),
                ])
            };
            if info.elements.len() == 3 {
                let c = read()?;
                for i in 0..3 {
                    all[i] += c[i];
                }
            } else {
                for element in info.elements {
                    let c = read()?;
                    for i in 0..3 {
                        elements[*element as usize][i] += c[i];
                    }
                }
            }
        }

        let mut min_roll = Fire as usize;

        if elements[Cold as usize][0] < elements[min_roll][0] {
            min_roll = Cold as usize;
        }

        if elements[Lightning as usize][0] < elements[min_roll][0] {
            min_roll = Lightning as usize;
        }

        let total_value = all[0] + elements[min_roll][0];
        let total_min = all[1] + elements[min_roll][1];
        let total_max = all[2] + elements[min_roll][2];

        if total_value == 0.0 {
            // dont even bother if have none
            ctx.filters.retain(|f| !Rc::ptr_eq(f, &filter));
            return Ok(());
        }

        let dp = Js::Bool(false);

        let bounds_min = percent_roll(total_min, -0.0, Method::Floor, &dp);
        let bounds_max = percent_roll(total_max, 0.0, Method::Ceil, &dp);

        let mut default_min = percent_roll(total_value, -ctx.search_in_range, Method::Floor, &dp);
        let mut default_max = percent_roll(total_value, ctx.search_in_range, Method::Ceil, &dp);

        default_min = js_max(default_min, bounds_min);
        default_max = js_min(default_max, bounds_max);

        fset(
            &filter,
            "roll",
            jsobj! {
                "value" => round_roll(total_value, &dp),
                "min" => default_min,
                "max" => Js::Undef,
                "default" => jsobj! { "min" => default_min, "max" => default_max },
                "bounds" => Js::Undef,
                "dp" => dp,
                "isNegated" => false,
            },
        );
    }
    Ok(())
}
