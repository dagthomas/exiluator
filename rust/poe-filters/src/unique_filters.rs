//! `filters/create-unique-filters.ts`.
use crate::common::{F, fget, fset, fset_in, ty};
use crate::data::Data;
use crate::item_property::{Prop, prop_to_filter};
use crate::js::{Js, R, js_min};
use crate::jsobj;
use crate::stat_filters::{Ctx, calculated_stat_to_filter};

pub const PRESET_UNIQUES: &[&str] = &["Mageblood"];

fn starts_with(value: &Js, prefix: &str) -> R<bool> {
    match value {
        Js::Str(s) => Ok(s.starts_with(prefix)),
        Js::Undef | Js::Null => {
            value.get("startsWith")?;
            Ok(false)
        }
        _ => Err("TypeError: s.stat.ref.startsWith is not a function".to_string()),
    }
}

/// `createMagebloodFilters(item, statsByType, opts)`.
pub fn create_mageblood_filters(
    data: &Data,
    item: &Js,
    stats_by_type: &Js,
    opts: &Js,
) -> R<Vec<F>> {
    let search_in_range = js_min(2.0, opts.get("searchStatRange")?.num());
    let mut ctx = Ctx {
        data,
        item: item.clone(),
        search_in_range,
        filters: Vec::new(),
        stats_by_type: stats_by_type.list("ctx.statsByType", "filter")?.to_vec(),
    };

    // push all but the "Legacy of #" stats
    let mut others = Vec::new();
    for s in &ctx.stats_by_type {
        if !s.get("type")?.is(ty::EXPLICIT)
            || starts_with(&s.path(&["stat", "ref"])?, "All Mage's Legacies")?
        {
            others.push(s.clone());
        }
    }
    for m in &others {
        let filter = calculated_stat_to_filter(data, m, ctx.search_in_range, item, true)?;
        ctx.filters.push(filter);
    }

    let mut legacies = Vec::new();
    for s in &ctx.stats_by_type {
        if s.get("type")?.is(ty::EXPLICIT) && starts_with(&s.path(&["stat", "ref"])?, "Legacy")? {
            legacies.push(s.clone());
        }
    }

    let duplicates = 4.0 - legacies.len() as f64;
    let mut legacy_sources = Vec::new();
    for s in &legacies {
        match s.get("sources")? {
            Js::Arr(list) => legacy_sources.extend(list.iter().cloned()),
            other => legacy_sources.push(other),
        }
    }
    let dup_filter = prop_to_filter(
        &ctx,
        Prop {
            disabled: Some(false),
            hidden: Some("dont_hide_me"),
            ..Prop::new(
                "Duplicates: #",
                "item.duplicates",
                jsobj! { "min" => duplicates, "max" => duplicates, "value" => duplicates },
                legacy_sources,
            )
        },
    )?;
    fset_in(
        &dup_filter,
        &["roll"],
        "bounds",
        jsobj! { "min" => 0.0, "max" => 3.0 },
    )?;
    fset_in(&dup_filter, &["roll"], "min", duplicates)?;
    ctx.filters.push(dup_filter);

    for m in &legacies {
        // copy to not modify original, causing infinite refEffect loop
        let mut copied_mod = m.json_roundtrip();
        let mut source = copied_mod.get("sources")?.at(0)?;
        let option = source.get("contributes")?.opt("option");
        source.set(
            "contributes",
            jsobj! { "value" => 0.0, "min" => 0.0, "max" => 0.0, "option" => option },
        )?;

        copied_mod.set("sources", Js::from(vec![source]))?;
        let f = calculated_stat_to_filter(data, &copied_mod, ctx.search_in_range, item, true)?;
        fset(&f, "roll", Js::Undef);
        ctx.filters.push(f);
    }

    for filter in &ctx.filters {
        let hidden = fget(filter, "hidden");
        if !hidden.truthy() {
            fset(filter, "disabled", false);
        }
        if hidden.is("dont_hide_me") {
            fset(filter, "hidden", Js::Undef);
        }
    }

    Ok(ctx.filters)
}
