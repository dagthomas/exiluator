//! The trade-filter creation of the price check (`renderer/src/web/price-check/filters`),
//! ported from TypeScript: [`create_presets`] returns what `createPresets` returns.
#![forbid(unsafe_code)]

mod common;
mod data;
mod item_filters;
mod item_property;
mod js;
mod modifiers;
mod pseudo;
mod stat_filters;
mod unique_filters;

pub use data::{Data, Sources};

use common::{cat, filters_to_js, has_crafting_value, likely_finished_item, one_of, rarity};
use item_filters::create_filters;
use js::{Js, R};
use modifiers::sum_stats_by_mod_type;
use serde_json::Value;
use stat_filters::{create_exact_stat_filters, init_ui_mod_filters};
use unique_filters::{PRESET_UNIQUES, create_mageblood_filters};

const ROMAN_NUMERALS: &[&str] = &["I", "II", "III", "IV", "V"];

/// `config` has the shape of `defaultHarnessConfig()` in renderer/rust-harness/stubs/config.ts.
/// `item` is a parsed item as JSON; `opts` as in the fixtures. Returns what `createPresets` returns,
/// as JSON; `Err("ClassName: message")` where the original throws.
pub fn create_presets(
    data: &Data,
    config: &Value,
    item: &Value,
    opts: &Value,
) -> Result<Value, String> {
    // The settings are only read by the item editor (`fill-augments.ts`), which
    // `createPresets` does not reach.
    let _ = config;
    let item = Js::from_json(item);
    let opts = Js::from_json(opts);
    let presets = presets(data, &item, &opts)?;
    Ok(presets.to_json().unwrap_or(Value::Null))
}

fn preset(id: Js, filters: Js, stats: Js) -> Js {
    jsobj! { "id" => id, "filters" => filters, "stats" => stats }
}

fn presets(data: &Data, item: &Js, opts: &Js) -> R<Js> {
    let info = item.get("info")?;
    let ref_name = info.get("refName")?;

    // logbooks aren't real anymore
    if ref_name.is("logbook here") {
        let areas = item.get("logbookAreaMods")?;
        let mut presets = Vec::new();
        for (idx, area) in areas
            .list("item.logbookAreaMods", "map")?
            .iter()
            .enumerate()
        {
            let filters = create_filters(data, item, opts, true)?;
            let stats_by_type = Js::from(sum_stats_by_mod_type(area)?);
            let stats = create_exact_stat_filters(data, item, &stats_by_type, opts)?;
            let id = ROMAN_NUMERALS
                .get(idx)
                .map_or(Js::Undef, |id| Js::from(*id));
            presets.push(preset(id, filters, filters_to_js(&stats)));
        }
        return Ok(jsobj! { "active" => ROMAN_NUMERALS[0], "presets" => presets });
    }

    let item_rarity = item.get("rarity")?;
    let category = item.get("category")?;
    let exact_only = item.get("isUnidentified")?.truthy()
        || item_rarity.is(rarity::NORMAL)
        || (!info.get("craftable")?.truthy() && !item_rarity.is(rarity::UNIQUE))
        || (one_of(
            &category,
            &[
                cat::FLASK,
                cat::RELIC,
                cat::SANCTUM_RELIC,
                cat::TINCTURE,
                cat::MAP,
                cat::MEMORY_LINE,
                cat::INVITATION,
                cat::HEIST_CONTRACT,
                cat::HEIST_BLUEPRINT,
                cat::SENTINEL,
                cat::TABLET,
                cat::WOMBGIFT,
                cat::ASSASSIN_COIN,
            ],
        ) && !item_rarity.is(rarity::UNIQUE))
        || (category.is(cat::CURRENCY) && item.get("trials")?.opt("numberOfTrials").truthy());

    let exact_preset = |id: &str| -> R<Js> {
        let filters = create_filters(data, item, opts, true)?;
        let stats = create_exact_stat_filters(data, item, &item.get("statsByType")?, opts)?;
        Ok(preset(Js::from(id), filters, filters_to_js(&stats)))
    };

    if exact_only {
        return Ok(jsobj! {
            "active" => "filters.preset_exact",
            "presets" => vec![exact_preset("filters.preset_exact")?],
        });
    }

    if one_of(&ref_name, PRESET_UNIQUES) {
        // createUniquePresets: Mageblood
        let filters = create_filters(data, item, opts, true)?;
        let stats = create_mageblood_filters(data, item, &item.get("statsByType")?, opts)?;
        return Ok(jsobj! {
            "active" => "filters.preset_exact",
            "presets" => vec![preset(
                Js::from("filters.preset_exact"),
                filters,
                filters_to_js(&stats),
            )],
        });
    }

    // TODO: pseudo change here
    let pseudo_preset = preset(
        Js::from("filters.preset_pseudo"),
        create_filters(data, item, opts, false)?,
        filters_to_js(&init_ui_mod_filters(data, item, opts)?),
    );

    if likely_finished_item(item)? || !has_crafting_value(item)? {
        return Ok(jsobj! {
            "active" => "filters.preset_pseudo",
            "presets" => vec![pseudo_preset],
        });
    }

    let base_item_preset = exact_preset("filters.preset_base_item")?;

    Ok(jsobj! {
        "active" => "filters.preset_pseudo",
        "presets" => vec![pseudo_preset, base_item_preset],
    })
}
