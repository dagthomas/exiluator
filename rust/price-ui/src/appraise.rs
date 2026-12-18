//! What the listings say an item is worth. Every asking price is turned into divines at
//! the exchange's current rates, so listings in different currencies count together.
//! Listings that look like price fixing are set aside (far below the rest, or cheap and
//! still unsold after days), then the cheapest and dearest tenth of what is left; the
//! estimate is the middle of the rest, with fresh listings counting for more than old ones,
//! which have stayed up because they are too dear.

use crate::trade::{Listing, Rates, Results};

/// What became of a listing in the estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    Kept,
    /// The cheapest or dearest tenth.
    Trimmed,
    /// Far below what the rest ask: a mistake, or bait.
    Outlier,
    /// Cheap and still unsold after days: what price fixers' bait looks like.
    Fixer,
    /// No price, or one in a currency without a rate.
    Unpriced,
}

#[derive(Debug, Clone)]
pub struct Sample {
    /// Where it is in the results.
    pub index: usize,
    /// Its price in the estimate's unit.
    pub value: f64,
    pub fate: Fate,
}

#[derive(Debug, Clone)]
pub struct Appraisal {
    /// The currency the figures are in.
    pub unit: String,
    /// Every priced listing, cheapest first.
    pub samples: Vec<Sample>,
    /// The middle of the kept listings, fresh ones weighing more.
    pub estimate: f64,
    /// What to list it at to sell soon: a little under the estimate.
    pub sell: f64,
    pub low: f64,
    pub high: f64,
    pub kept: usize,
    pub trimmed: usize,
    pub fixers: usize,
    pub outliers: usize,
    pub confidence: &'static str,
}

/// A listing up for longer than this, still cheap, is likely bait.
const FIXER_AGE: u64 = 2 * 86_400;

/// How much a listing counts, by how long it has been up.
fn weight(age: Option<u64>) -> f64 {
    match age {
        Some(0..3600) => 1.0,
        Some(3600..86_400) => 0.75,
        Some(86_400..259_200) => 0.5,
        Some(_) => 0.3,
        None => 0.6,
    }
}

fn median(sorted: &[f64]) -> f64 {
    sorted[sorted.len() / 2]
}

/// The value at which half the weight is on either side.
fn weighted_median(pairs: &[(f64, f64)]) -> f64 {
    let total: f64 = pairs.iter().map(|(_, w)| w).sum();
    let mut run = 0.;
    for &(value, w) in pairs {
        run += w;
        if run >= total / 2. {
            return value;
        }
    }
    pairs.last().map_or(0., |p| p.0)
}

/// The currency a price in divines reads best in: divines from one up, else chaos from
/// one up, else exalted.
fn unit_for(divines: f64, rates: &Rates) -> &'static str {
    if divines >= 1. {
        "divine"
    } else if rates.from_divines(divines, "chaos").is_some_and(|c| c >= 1.) {
        "chaos"
    } else {
        "exalted"
    }
}

impl Appraisal {
    pub fn of(results: &Results, rates: Option<&Rates>) -> Option<Appraisal> {
        Self::from_listings(&results.listings, rates)
    }

    pub fn from_listings(listings: &[Listing], rates: Option<&Rates>) -> Option<Appraisal> {
        // Each price in divines; without rates, only the listings in the cheapest one's
        // currency count, at face value.
        let first = listings.iter().find_map(|l| l.price.as_ref())?.currency.clone();
        let base = |l: &Listing| -> Option<f64> {
            let p = l.price.as_ref()?;
            match rates {
                Some(rates) => rates.to_divines(p.amount, &p.currency),
                None => (p.currency == first).then_some(p.amount),
            }
        };
        let mut priced: Vec<(usize, f64, Option<u64>)> = listings
            .iter()
            .enumerate()
            .filter_map(|(i, l)| base(l).filter(|v| *v > 0.).map(|v| (i, v, l.age)))
            .collect();
        if priced.is_empty() {
            return None;
        }
        priced.sort_by(|a, b| a.1.total_cmp(&b.1));
        let values: Vec<f64> = priced.iter().map(|p| p.1).collect();
        let middle = median(&values);

        let mut fates = vec![Fate::Kept; priced.len()];
        // Bait: far under the middle, or cheap and unsold for days. Only from the cheap end,
        // and never so many that nothing is left.
        for (n, &(_, value, age)) in priced.iter().enumerate().take(priced.len() / 2) {
            if value < middle * 0.75 && age.is_some_and(|a| a > FIXER_AGE) {
                fates[n] = Fate::Fixer;
            } else if value < middle * 0.5 {
                fates[n] = Fate::Outlier;
            }
        }
        // Then the cheapest and dearest tenth of what is left.
        let rest: Vec<usize> = (0..priced.len()).filter(|&n| fates[n] == Fate::Kept).collect();
        let cut = if rest.len() >= 5 { (rest.len() as f64 * 0.1).round() as usize } else { 0 };
        for &n in rest.iter().take(cut).chain(rest.iter().rev().take(cut)) {
            fates[n] = Fate::Trimmed;
        }

        let kept: Vec<(f64, f64)> = priced
            .iter()
            .zip(&fates)
            .filter(|(_, f)| **f == Fate::Kept)
            .map(|(p, _)| (p.1, weight(p.2)))
            .collect();
        let estimate = weighted_median(&kept);
        let low = kept.first().map_or(estimate, |k| k.0);
        let high = kept.last().map_or(estimate, |k| k.0);
        // The middle half of what was kept: how much the market agrees.
        let (q1, q3) = (kept[kept.len() / 4].0, kept[(kept.len() * 3) / 4].0);
        let spread = if q1 > 0. { q3 / q1 } else { f64::INFINITY };
        let confidence = match kept.len() {
            n if n >= 8 && spread <= 1.6 => "HIGH",
            n if n >= 4 && spread <= 3. => "FAIR",
            _ => "LOW",
        };

        // Into the currency the estimate reads best in.
        let (unit, scale) = match rates {
            Some(rates) => {
                let unit = unit_for(estimate, rates);
                (unit.to_owned(), rates.per_divine(unit).unwrap_or(1.))
            }
            None => (first, 1.),
        };
        let samples = priced
            .iter()
            .zip(&fates)
            .map(|(p, f)| Sample { index: p.0, value: p.1 * scale, fate: *f })
            .collect();
        let count = |fate: Fate| fates.iter().filter(|f| **f == fate).count();
        Some(Appraisal {
            unit,
            samples,
            estimate: estimate * scale,
            // A tenth under the middle, but no more than a little under the cheapest kept.
            sell: (estimate * 0.9).max(low * 0.95).min(estimate) * scale,
            low: low * scale,
            high: high * scale,
            kept: kept.len(),
            trimmed: count(Fate::Trimmed),
            fixers: count(Fate::Fixer),
            outliers: count(Fate::Outlier),
            confidence,
        })
    }

    /// What became of the listing at `index` in the results.
    pub fn fate(&self, index: usize) -> Fate {
        self.samples.iter().find(|s| s.index == index).map_or(Fate::Unpriced, |s| s.fate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trade::Price;

    fn listing(amount: f64, currency: &str, age: u64) -> Listing {
        Listing {
            price: Some(Price { amount, currency: currency.into() }),
            item_level: None,
            age: Some(age),
            account: String::new(),
            stock: None,
        }
    }

    fn rates() -> Rates {
        Rates::parse(&serde_json::json!({ "core": { "rates": { "exalted": 200, "chaos": 30 } } }))
    }

    #[test]
    fn mixed_currencies_count_together() {
        // 5 exalted is far under 2–5 chaos (60–150 exalted): it is bait, not the price.
        let mut listings = vec![listing(5., "exalted", 60)];
        listings.extend([2., 2., 3., 3., 3., 3., 4., 5., 5.].map(|c| listing(c, "chaos", 600)));
        let a = Appraisal::from_listings(&listings, Some(&rates())).unwrap();
        assert_eq!(a.unit, "chaos");
        assert_eq!(a.fate(0), Fate::Outlier);
        assert!((a.estimate - 3.).abs() < 1e-9, "{}", a.estimate);
    }

    #[test]
    fn the_cheapest_and_dearest_tenth_are_trimmed() {
        let listings: Vec<Listing> = (1..=20).map(|n| listing(10. + n as f64, "divine", 60)).collect();
        let a = Appraisal::from_listings(&listings, Some(&rates())).unwrap();
        assert_eq!(a.trimmed, 4);
        assert_eq!(a.fixers, 0);
        assert_eq!(a.low, 13.);
        assert_eq!(a.high, 28.);
        assert_eq!(a.unit, "divine");
    }

    #[test]
    fn old_cheap_listings_are_bait() {
        let mut listings = vec![listing(6., "divine", 5 * 86_400)];
        listings.extend((0..9).map(|_| listing(10., "divine", 600)));
        let a = Appraisal::from_listings(&listings, Some(&rates())).unwrap();
        assert_eq!(a.fate(0), Fate::Fixer);
        assert_eq!(a.estimate, 10.);
        assert!(a.sell < a.estimate);
    }

    #[test]
    fn fresh_listings_weigh_more() {
        // Three fresh at 10, four old at 14: the middle leans to the fresh ones.
        let mut listings: Vec<Listing> = (0..3).map(|_| listing(10., "divine", 60)).collect();
        listings.extend((0..4).map(|_| listing(14., "divine", 4 * 86_400)));
        let a = Appraisal::from_listings(&listings, Some(&rates())).unwrap();
        assert_eq!(a.estimate, 10.);
    }

    #[test]
    fn without_rates_only_the_first_currency_counts() {
        let listings = vec![listing(2., "chaos", 60), listing(100., "exalted", 60), listing(3., "chaos", 60)];
        let a = Appraisal::from_listings(&listings, None).unwrap();
        assert_eq!(a.unit, "chaos");
        assert_eq!(a.fate(1), Fate::Unpriced);
        assert_eq!(a.samples.len(), 2);
    }
}
