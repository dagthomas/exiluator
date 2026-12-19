//! `filters/create-item-filters.ts`.
use crate::common::{
    ARMOUR, CONSUMABLE_CRAFTABLE_ITEM, GEM, MAGIC_ONLY_OR_UNIQUE_ITEM, WEAPON, cat,
    max_useful_item_level, one_of, rarity, ty,
};
use crate::data::Data;
use crate::js::{Js, Obj, R, js_min};
use crate::{jsobj, obj};

const SPECIAL_SUPPORT_GEM: &[&str] = &["Empower Support", "Enlighten Support", "Enhance Support"];

/// Keys of `CATEGORY_TO_TRADE_ID` (`trade/pathofexile-trade.ts`).
const CATEGORY_TO_TRADE_ID: &[&str] = &[
    cat::MAP,
    cat::ABYSS_JEWEL,
    cat::AMULET,
    cat::BELT,
    cat::BODY_ARMOUR,
    cat::BOOTS,
    cat::BOW,
    cat::CLAW,
    cat::DAGGER,
    cat::FISHING_ROD,
    cat::FLASK,
    cat::GLOVES,
    cat::HELMET,
    cat::JEWEL,
    cat::ONE_HANDED_AXE,
    cat::ONE_HANDED_MACE,
    cat::ONE_HANDED_SWORD,
    cat::QUIVER,
    cat::RING,
    cat::RUNE_DAGGER,
    cat::SCEPTRE,
    cat::TOWER_SHIELD,
    cat::TARGE,
    cat::CREST_SHIELD,
    cat::STAFF,
    cat::TRAP,
    cat::TWO_HANDED_AXE,
    cat::TWO_HANDED_MACE,
    cat::TWO_HANDED_SWORD,
    cat::WAND,
    cat::WARSTAFF,
    cat::CLUSTER_JEWEL,
    cat::HEIST_BLUEPRINT,
    cat::HEIST_CONTRACT,
    cat::HEIST_TOOL,
    cat::HEIST_BROOCH,
    cat::HEIST_GEAR,
    cat::HEIST_CLOAK,
    cat::TRINKET,
    cat::SANCTUM_RELIC,
    cat::TINCTURE,
    cat::CHARM,
    cat::CROSSBOW,
    cat::SKILL_GEM,
    cat::SUPPORT_GEM,
    cat::META_GEM,
    cat::FOCUS,
    cat::SPEAR,
    cat::FLAIL,
    cat::BUCKLER,
    cat::TABLET,
    cat::MAP_FRAGMENT,
    cat::TALISMAN,
    cat::WAYSTONE,
];

fn has_useful_quality(category: &Js) -> bool {
    one_of(category, &[cat::FLASK, cat::CHARM, cat::TINCTURE])
        || one_of(category, WEAPON)
        || one_of(category, ARMOUR)
}

/// `t(opts, info)`.
fn t(opts: &Js, info: &Js) -> R<Js> {
    if opts.get("useEn")?.truthy() {
        info.get("refName")
    } else {
        info.get("name")
    }
}

fn base_type_search(opts: &Js, info: &Js, trade_info: &Js) -> R<Js> {
    Ok(jsobj! {
        "baseType" => info.get("name")?,
        "baseTypeTrade" => t(opts, trade_info)?,
    })
}

fn numeric(value: Js, disabled: bool) -> Js {
    jsobj! { "value" => value, "disabled" => disabled }
}

fn set(filters: &mut Obj, key: &str, value: Js) {
    filters.insert(key.to_string(), value);
}

/// `createFilters(item, { ...opts, exact })`.
pub fn create_filters(data: &Data, item: &Js, opts: &Js, exact: bool) -> R<Js> {
    let info = item.get("info")?;
    let ref_name = info.get("refName")?;
    let category = item.get("category")?;
    let item_rarity = item.get("rarity")?;
    let trade_tag = info.get("tradeTag")?;

    let mut filters = obj! {
        "searchExact" => obj! {},
        "trade" => jsobj! {
            "offline" => false,
            "onlineInLeague" => false,
            "listingType" => opts.get("listingType")?.or_nullish(Js::from("securable")),
            "listed" => Js::Null,
            "currency" => opts.get("currency")?,
            "league" => opts.get("league")?,
            "collapseListings" => opts.get("collapseListings")?,
        },
    };

    if category.truthy() && one_of(&category, GEM) && !trade_tag.truthy() {
        return create_gem_filters(data, item, filters, opts);
    }
    if category.is(cat::UNCUT_GEM) {
        return create_uncut_gem_filters(data, item, filters, opts);
    }
    if category.is(cat::CURRENCY) && item.get("trials")?.truthy() {
        return create_trials_filters(item, filters, opts);
    }
    if category.is(cat::CAPTURED_BEAST) {
        set(
            &mut filters,
            "searchExact",
            jsobj! { "baseType" => info.get("name")?, "baseTypeTrade" => ref_name },
        );
        return Ok(Js::from(filters));
    }
    let stack_size = item.get("stackSize")?;
    if stack_size.truthy() || trade_tag.truthy() {
        let enabled = stack_size.truthy()
            && stack_size.get("value")?.num() > 1.0
            && opts.get("activateStockFilter")?.truthy();
        set(
            &mut filters,
            "stackSize",
            numeric(stack_size.opt("value").or(Js::Num(1.0)), !enabled),
        );
    }
    if category.is(cat::INVITATION) {
        set(
            &mut filters,
            "searchExact",
            base_type_search(opts, &info, &info)?,
        );
        return Ok(Js::from(filters));
    }
    if category.is(cat::METAMORPH_SAMPLE) {
        set(
            &mut filters,
            "searchExact",
            base_type_search(opts, &info, &info)?,
        );
        set(
            &mut filters,
            "itemLevel",
            numeric(item.get("itemLevel")?, false),
        );
        return Ok(Js::from(filters));
    }
    if category.is(cat::DIVINATION_CARD)
        || category.is(cat::CURRENCY)
        || ref_name.is("Charged Compass")
    {
        set(
            &mut filters,
            "searchExact",
            base_type_search(opts, &info, &info)?,
        );
        if ref_name.is("Chronicle of Atzoatl") {
            let value = floor_to_bracket(
                item.get("areaLevel")?.num(),
                &[1.0, 68.0, 73.0, 75.0, 78.0, 80.0],
            );
            set(&mut filters, "areaLevel", numeric(Js::Num(value), false));
        }
        if ref_name.is("Mirrored Tablet") || ref_name.is("Forbidden Tome") {
            set(
                &mut filters,
                "areaLevel",
                numeric(item.get("areaLevel")?, false),
            );
        }
        if ref_name.is("Filled Coffin") {
            set(
                &mut filters,
                "itemLevel",
                numeric(item.get("itemLevel")?, false),
            );
        }
        return Ok(Js::from(filters));
    }

    let unique_search = |filters: &mut Obj| -> R<()> {
        let base = data
            .item_by_ref("ITEM", &info.get("unique")?.get("base")?)
            .get("0")?;
        set(
            filters,
            "searchExact",
            jsobj! {
                "name" => info.get("name")?,
                "nameTrade" => t(opts, &info)?,
                "baseTypeTrade" => t(opts, &base)?,
            },
        );
        Ok(())
    };

    // "endgame" items (map-like items) (also uniques??)
    if category.is(cat::MAP) {
        if item_rarity.is(rarity::UNIQUE) && info.get("unique")?.truthy() {
            unique_search(&mut filters)?;
        } else {
            set(
                &mut filters,
                "searchExact",
                base_type_search(opts, &info, &info)?,
            );
            set(
                &mut filters,
                "searchRelaxed",
                jsobj! { "category" => category.clone(), "disabled" => false },
            );
        }

        let blighted = item.get("mapBlighted")?;
        if blighted.truthy() {
            set(&mut filters, "mapBlighted", jsobj! { "value" => blighted });
        }

        set(
            &mut filters,
            "mapTier",
            numeric(item.get("mapTier")?, false),
        );
    } else if ref_name.is("Expedition Logbook") {
        set(
            &mut filters,
            "searchExact",
            base_type_search(opts, &info, &info)?,
        );
        set(
            &mut filters,
            "areaLevel",
            numeric(item.get("areaLevel")?, false),
        );
    } else if category.is(cat::HEIST_BLUEPRINT) {
        set(
            &mut filters,
            "searchRelaxed",
            jsobj! { "category" => category.clone(), "disabled" => true },
        );
        set(
            &mut filters,
            "searchExact",
            base_type_search(opts, &info, &info)?,
        );
        set(
            &mut filters,
            "areaLevel",
            numeric(item.get("areaLevel")?, false),
        );

        let wings = item.get("heist")?.opt("wingsRevealed");
        if wings.truthy() {
            set(&mut filters, "heistWingsRevealed", numeric(wings, false));
        }
    } else if item_rarity.is(rarity::UNIQUE) && info.get("unique")?.truthy() {
        unique_search(&mut filters)?;
    } else {
        set(
            &mut filters,
            "searchExact",
            base_type_search(opts, &info, &info)?,
        );
        let mut disabled = exact;
        if ref_name.is("Trarthan Cannon") {
            let mut relaxed = base_type_search(opts, &info, &info)?;
            relaxed.set("disabled", Js::Bool(disabled))?;
            set(&mut filters, "searchRelaxed", relaxed);
        } else if category.truthy() && one_of(&category, CATEGORY_TO_TRADE_ID) {
            if category.is(cat::CLUSTER_JEWEL)
                || category.is(cat::CHARM)
                || category.is(cat::SANCTUM_RELIC)
            {
                disabled = true;
            }
            set(
                &mut filters,
                "searchRelaxed",
                jsobj! { "category" => category.clone(), "disabled" => disabled },
            );
        }
    }

    let sentinel_charge = item.get("sentinelCharge")?;
    if !sentinel_charge.is_nullish() {
        set(
            &mut filters,
            "sentinelCharge",
            numeric(sentinel_charge, false),
        );
    }

    let quality = item.get("quality")?;
    if quality.truthy() {
        let q = quality.num();
        if q >= 20.0 && category.is(cat::FLASK) {
            // show if 20 but only enable if greater than 20
            set(&mut filters, "quality", numeric(quality.clone(), q <= 20.0));
        } else if q > 20.0 && category.truthy() && has_useful_quality(&category) {
            set(
                &mut filters,
                "quality",
                numeric(quality.clone(), item_rarity.is(rarity::RARE)),
            );
        } else if category.is(cat::CHARM) {
            set(&mut filters, "quality", numeric(quality.clone(), q < 10.0));
        }
    }

    let gem_sockets = item.get("gemSockets")?;
    let linked = gem_sockets.opt("linked");
    if linked.truthy() {
        set(&mut filters, "linkedSockets", numeric(linked, false));
    }
    let white = gem_sockets.opt("white");
    if white.truthy() {
        set(&mut filters, "whiteSockets", numeric(white, false));
    }

    let augment_sockets = item.get("augmentSockets")?;
    if augment_sockets.truthy() {
        let available = augment_sockets.get("available")?;
        if available.truthy() {
            let disabled = augment_sockets.get("current")?.num()
                <= augment_sockets.get("normal")?.num()
                && !item.get("isCorrupted")?.truthy();
            set(&mut filters, "augmentSockets", numeric(available, disabled));
        }
    }
    if !filters.get("itemEditorSelection").is_some_and(Js::truthy) {
        set(
            &mut filters,
            "itemEditorSelection",
            jsobj! { "disabled" => true, "editing" => false, "value" => "None" },
        );
    }

    let requires = item.get("requires")?;
    if requires.truthy() && item_rarity.is(rarity::RARE) && !exact {
        let level = requires.get("level")?;
        if level.truthy() && level.num() <= 75.0 {
            let item_level = item.get("itemLevel")?;
            if item_level.truthy() && item_level.num() <= 75.0 {
                set(
                    &mut filters,
                    "requires",
                    jsobj! { "level" => numeric(level, true) },
                );
            }
        }
    }

    let for_adorned_jewel =
        item_rarity.is(rarity::MAGIC) && (category.is(cat::JEWEL) || category.is(cat::ABYSS_JEWEL));

    let common_rarity = one_of(
        &item_rarity,
        &[rarity::NORMAL, rarity::MAGIC, rarity::RARE, rarity::UNIQUE],
    );
    let is_corrupted = item.get("isCorrupted")?;
    if !item.get("isUnmodifiable")?.truthy() && !category.is(cat::MAP) && common_rarity {
        set(
            &mut filters,
            "corrupted",
            jsobj! {
                "value" => is_corrupted.truthy(),
                "twice" => is_corrupted.opt("twice").truthy(),
                "exact" => for_adorned_jewel,
            },
        );
    }

    if for_adorned_jewel
        || (exact
            && item_rarity.is(rarity::MAGIC)
            && !one_of(&category, CONSUMABLE_CRAFTABLE_ITEM)
            && !one_of(&category, MAGIC_ONLY_OR_UNIQUE_ITEM))
    {
        set(
            &mut filters,
            "rarity",
            jsobj! { "value" => "magic", "disabled" => false },
        );
    } else if item_rarity.is(rarity::NORMAL) && !ref_name.is("Idol of Estazunti") && exact {
        // Since chance orbs only work on normal items
        set(
            &mut filters,
            "rarity",
            jsobj! { "value" => "normal", "disabled" => false },
        );
    } else if one_of(&item_rarity, &[rarity::NORMAL, rarity::MAGIC, rarity::RARE]) {
        set(
            &mut filters,
            "rarity",
            jsobj! { "value" => "nonunique", "disabled" => false },
        );
    }

    if item.get("isMirrored")?.truthy() {
        set(&mut filters, "mirrored", jsobj! { "disabled" => false });
    }

    if item.get("isSanctified")?.truthy() {
        set(&mut filters, "sanctified", jsobj! { "disabled" => false });
    }

    if !item.get("isFractured")?.truthy() && exact {
        set(&mut filters, "fractured", jsobj! { "value" => false });
    }

    if item.get("isFoil")?.truthy() {
        set(&mut filters, "foil", jsobj! { "disabled" => true });
    }

    let influences = item.get("influences")?;
    let influence_count = influences.get("length")?;
    if influence_count.truthy() && influence_count.num() <= 2.0 {
        let list = influences
            .list("item.influences", "map")?
            .iter()
            .map(|influence| jsobj! { "value" => influence.clone(), "disabled" => !exact })
            .collect::<Vec<_>>();
        set(&mut filters, "influences", Js::from(list));
    }

    let item_level = item.get("itemLevel")?;
    if item_level.truthy() {
        let level = item_level.num();
        if max_useful_item_level(&category) != 1.0
            && !item_rarity.is(rarity::UNIQUE)
            && !category.is(cat::MAP)
            && !category.is(cat::HEIST_BLUEPRINT)
            && !category.is(cat::HEIST_CONTRACT)
            && !category.is(cat::MEMORY_LINE)
            && !ref_name.is("Expedition Logbook")
        {
            if category.is(cat::CLUSTER_JEWEL) {
                set(
                    &mut filters,
                    "itemLevel",
                    jsobj! {
                        "value" => floor_to_bracket(level, &[1.0, 50.0, 68.0, 75.0, 84.0]),
                        "max" => ceil_to_bracket(level, &[100.0, 74.0, 67.0, 49.0]),
                        "disabled" => !exact,
                    },
                );
            } else {
                // TODO limit level by item type
                set(
                    &mut filters,
                    "itemLevel",
                    numeric(
                        Js::Num(js_min(level, max_useful_item_level(&category))),
                        !exact || category.is(cat::FLASK) || category.is(cat::CHARM),
                    ),
                );
            }
        }

        if item_rarity.is(rarity::UNIQUE) {
            if item.get("isUnidentified")?.truthy() && ref_name.is("Watcher's Eye") {
                set(
                    &mut filters,
                    "itemLevel",
                    numeric(item_level.clone(), false),
                );
            }

            if level >= 75.0
                && one_of(
                    &ref_name,
                    &[
                        "Agnerod",
                        "Agnerod East",
                        "Agnerod North",
                        "Agnerod South",
                        "Agnerod West",
                    ],
                )
            {
                // https://pathofexile.gamepedia.com/The_Vinktar_Square
                let normalized = if level >= 82.0 {
                    82.0
                } else if level >= 80.0 {
                    80.0
                } else if level >= 78.0 {
                    78.0
                } else {
                    75.0
                };
                set(
                    &mut filters,
                    "itemLevel",
                    numeric(Js::Num(normalized), false),
                );
            }
        }
    }

    if item.get("isUnidentified")?.truthy() {
        let tier = item.get("unidentifiedTier")?;
        if tier.truthy() {
            let disabled = tier.num() < 5.0;
            set(&mut filters, "unidentifiedTier", numeric(tier, disabled));
        } else {
            set(
                &mut filters,
                "unidentified",
                numeric(Js::Bool(true), !item_rarity.is(rarity::UNIQUE)),
            );
        }
    }

    if item.get("isVeiled")?.truthy() {
        let mut stat_refs = Vec::new();
        for calc in item
            .get("statsByType")?
            .list("item.statsByType", "filter")?
        {
            if calc.get("type")?.is(ty::VEILED) {
                stat_refs.push(calc.clone());
            }
        }
        let stat_refs = stat_refs
            .iter()
            .map(|calc| calc.get("stat")?.get("ref"))
            .collect::<R<Vec<_>>>()?;
        let mut veiled_count = 0.0;
        for m in item.get("newMods")?.list("item.newMods", "filter")? {
            if m.get("info")?.get("type")?.is(ty::VEILED) {
                veiled_count += 1.0;
            }
        }
        set(
            &mut filters,
            "veiled",
            jsobj! {
                "statRefs" => stat_refs,
                "value" => veiled_count,
                "disabled" => !item_rarity.is(rarity::UNIQUE),
            },
        );

        if !item_rarity.is(rarity::UNIQUE)
            && let Some(level_filter) = filters.get_mut("itemLevel")
            && level_filter.truthy()
        {
            level_filter.set("disabled", Js::Bool(false))?;
        }
    }

    if common_rarity && augment_sockets.truthy() && augment_sockets.get("empty")?.num() > 0.0 {
        set(&mut filters, "tempAugmentStorage", Js::from(Vec::new()));
    }

    Ok(Js::from(filters))
}

fn create_gem_filters(data: &Data, item: &Js, mut filters: Obj, opts: &Js) -> R<Js> {
    let info = item.get("info")?;
    let gem = info.get("gem")?;
    if !gem.get("transfigured")?.truthy() {
        set(
            &mut filters,
            "searchExact",
            base_type_search(opts, &info, &info)?,
        );
    } else {
        let normal_gem = data
            .item_by_ref("GEM", &gem.get("normalVariant")?)
            .get("0")?;
        set(
            &mut filters,
            "searchExact",
            base_type_search(opts, &info, &normal_gem)?,
        );
        set(
            &mut filters,
            "discriminator",
            jsobj! { "trade" => info.get("tradeDisc")? },
        );
    }

    let is_corrupted = item.get("isCorrupted")?;
    set(
        &mut filters,
        "corrupted",
        jsobj! {
            "value" => is_corrupted.truthy(),
            "twice" => is_corrupted.opt("twice").truthy(),
        },
    );

    let gem_level = item.get("gemLevel")?;
    let quality = item.get("quality")?;

    if gem.get("awakened")?.truthy() {
        set(
            &mut filters,
            "gemLevel",
            numeric(gem_level.clone(), gem_level.num() < 5.0),
        );
        if is_corrupted.truthy() && quality.truthy() {
            let disabled = quality.num() < 20.0;
            set(&mut filters, "quality", numeric(quality, disabled));
        }
        return Ok(Js::from(filters));
    }

    if one_of(&info.get("refName")?, SPECIAL_SUPPORT_GEM) {
        set(
            &mut filters,
            "gemLevel",
            numeric(gem_level.clone(), gem_level.num() < 3.0),
        );
        if is_corrupted.truthy() && quality.truthy() {
            set(&mut filters, "quality", numeric(quality, true));
        }
        return Ok(Js::from(filters));
    }

    let gem_sockets = item.get("gemSockets")?;
    if gem_sockets.truthy() {
        let number = gem_sockets.get("number")?;
        let disabled = number.num() < 3.0;
        set(&mut filters, "socketNumber", numeric(number, disabled));
    }

    if quality.truthy() {
        let disabled = quality.num() < 16.0;
        set(&mut filters, "quality", numeric(quality, disabled));
    }

    set(
        &mut filters,
        "gemLevel",
        numeric(gem_level.clone(), gem_level.num() < 19.0),
    );

    Ok(Js::from(filters))
}

fn create_uncut_gem_filters(data: &Data, item: &Js, mut filters: Obj, opts: &Js) -> R<Js> {
    let info = item.get("info")?;
    let ref_name = info.get("refName")?;
    let normal_gem = data.item_by_ref("ITEM", &ref_name).get("0")?;
    set(
        &mut filters,
        "searchExact",
        base_type_search(opts, &info, &normal_gem)?,
    );
    let gem_level = item.get("gemLevel")?.num();
    let range = if gem_level < 18.0 && !ref_name.is("Uncut Support Gem") {
        1.0
    } else {
        0.0
    };

    let mut level_filter = obj! { "value" => gem_level - range, "disabled" => false };
    if range != 0.0 {
        level_filter.insert("max".to_string(), Js::Num(gem_level + range));
    }
    set(&mut filters, "gemLevel", Js::from(level_filter));

    Ok(Js::from(filters))
}

fn create_trials_filters(item: &Js, mut filters: Obj, opts: &Js) -> R<Js> {
    let info = item.get("info")?;
    let ref_name = info.get("refName")?;
    set(
        &mut filters,
        "searchExact",
        base_type_search(opts, &info, &info)?,
    );
    let area_level = item.get("areaLevel")?;
    let points = ascendancy_points_by_area_level(&ref_name, area_level.num());

    set(
        &mut filters,
        "awardedAscendancyPoints",
        numeric(Js::Num(points), false),
    );
    set(&mut filters, "areaLevel", numeric(area_level, false));

    if ref_name.is("Inscribed Ultimatum") {
        let hint = item.get("trials")?.opt("ultimatumHint");
        if hint.truthy() {
            set(&mut filters, "ultimatumHint", numeric(hint, true));
        }
    }

    Ok(Js::from(filters))
}

fn ascendancy_points_by_area_level(ref_name: &Js, area_level: f64) -> f64 {
    let levels: &[f64] = match ref_name.as_str() {
        Some("Inscribed Ultimatum") => &[1.0, 60.0, 75.0],
        Some("Djinn Barya") => &[1.0, 45.0, 60.0, 75.0],
        _ => return 0.0,
    };
    let max_possible_points = levels.len();

    // cases not possible
    if area_level < 1.0 {
        return 1.0;
    } else if area_level > 80.0 {
        return max_possible_points as f64;
    }

    for i in (1..=max_possible_points).rev() {
        if area_level >= levels[i - 1] {
            return i as f64;
        }
    }

    1.0
}

fn floor_to_bracket(value: f64, brackets: &[f64]) -> f64 {
    let mut prev = brackets[0];
    for &num in brackets {
        if num > value {
            return prev;
        }
        prev = num;
    }
    prev
}

fn ceil_to_bracket(value: f64, brackets: &[f64]) -> f64 {
    let mut prev = brackets[0];
    for &num in brackets {
        if num < value {
            return prev;
        }
        prev = num;
    }
    prev
}
