//! The trade site, asked through the app's proxy (which holds the cookies and the browser
//! user agent the site wants).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow};
use serde_json::{Value, json};

/// How many listings are fetched (and shown) for the estimate: the trade site hands out
/// at most ten per fetch, so this takes two.
pub const FETCHED: usize = 20;
const PER_FETCH: usize = 10;

/// What each currency is worth in divine orbs, from the exchange's hourly figures.
#[derive(Debug, Clone, Default)]
pub struct Rates {
    divines: std::collections::HashMap<String, f64>,
    /// Every exchange item (currency, omens, bones, essences, runes…) in divines, by its
    /// name in lower case.
    named: std::collections::HashMap<String, f64>,
}

impl Rates {
    /// `amount` of `currency` in divines, when its rate is known.
    pub fn to_divines(&self, amount: f64, currency: &str) -> Option<f64> {
        Some(amount * self.divines.get(currency)?)
    }

    /// `divines` in `currency`.
    pub fn from_divines(&self, divines: f64, currency: &str) -> Option<f64> {
        self.divines.get(currency).filter(|&&v| v > 0.).map(|v| divines / v)
    }

    /// One of the item named `name` (as the game names it), in divines.
    pub fn named(&self, name: &str) -> Option<f64> {
        self.named.get(&name.to_lowercase()).copied()
    }

    /// `divines` as the window shows a price: in exalted orbs under a divine, else in
    /// divines. `None` without the exalted rate.
    pub fn price(&self, divines: f64) -> Option<(f64, &'static str)> {
        if divines >= 1. {
            return Some((divines, "div"));
        }
        Some((self.from_divines(divines, "exalted")?, "ex"))
    }

    /// How many of `currency` a divine buys.
    pub fn per_divine(&self, currency: &str) -> Option<f64> {
        self.from_divines(1., currency)
    }

    /// The figures the original app reads: `core.rates` gives how many exalted and chaos
    /// a divine buys; the currency overview gives every other currency in divines.
    pub fn parse(json: &Value) -> Rates {
        let mut divines = std::collections::HashMap::new();
        let mut named = std::collections::HashMap::new();
        for overview in json["itemOverviews"].as_array().into_iter().flatten() {
            // Exchange items have an id; uniques (many of a name) have none.
            for line in overview["lines"].as_array().into_iter().flatten() {
                if let (Some(_), Some(name), Some(value)) =
                    (line["id"].as_str(), line["name"].as_str(), line["primaryValue"].as_f64())
                    && value > 0.
                {
                    named.insert(name.to_lowercase(), value);
                }
            }
            if overview["type"] != "Currency" {
                continue;
            }
            for line in overview["lines"].as_array().into_iter().flatten() {
                if let (Some(id), Some(value)) = (line["id"].as_str(), line["primaryValue"].as_f64())
                    && value > 0.
                {
                    divines.insert(id.to_owned(), value);
                }
            }
        }
        for (id, per_divine) in json["core"]["rates"].as_object().into_iter().flatten() {
            if let Some(per) = per_divine.as_f64().filter(|&p| p > 0.) {
                divines.insert(id.clone(), 1. / per);
            }
        }
        divines.insert("divine".into(), 1.);
        named.insert("divine orb".into(), 1.);
        if let Some(ex) = divines.get("exalted") {
            named.insert("exalted orb".into(), *ex);
        }
        if let Some(chaos) = divines.get("chaos") {
            named.insert("chaos orb".into(), *chaos);
        }
        Rates { divines, named }
    }
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::blocking::Client,
    app: String,
}

#[derive(Debug, Clone)]
pub struct Price {
    pub amount: f64,
    pub currency: String,
}

#[derive(Debug, Clone)]
pub struct Listing {
    pub price: Option<Price>,
    pub item_level: Option<i64>,
    /// Seconds since it was listed.
    pub age: Option<u64>,
    pub account: String,
    /// For bulk offers: how many the seller has.
    pub stock: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Results {
    pub total: u64,
    pub listings: Vec<Listing>,
    /// The same search on the trade site, for a browser.
    pub web: Option<String>,
}

/// The trade site's page that runs `query` itself. The query goes in the link
/// rather than the search's id: the site now answers with long ids that its own
/// pages do not open (they show some other search), as the original app found.
fn web_page(kind: &str, league: &str, query: &Value) -> Option<String> {
    Some(format!(
        "https://www.pathofexile.com/trade2/{kind}/poe2/{}?q={}",
        encode(league),
        encode(&query.to_string())
    ))
}

fn encode(segment: &str) -> String {
    segment
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl Client {
    pub fn new(port: u16) -> Result<Client> {
        Ok(Client {
            http: reqwest::blocking::Client::builder().timeout(Duration::from_secs(20)).build()?,
            app: format!("http://127.0.0.1:{port}"),
        })
    }

    fn api(&self, path: &str) -> String {
        format!("{}/proxy/www.pathofexile.com/api/trade2/{path}", self.app)
    }

    fn json(&self, request: reqwest::blocking::RequestBuilder) -> Result<Value> {
        let response = request.send()?;
        let status = response.status();
        let url = response.url().path().to_owned();
        let body: Value = response.json().unwrap_or(Value::Null);
        crate::log(&format!(
            "{status} {url} total={} {}",
            body["total"],
            body["error"]["message"].as_str().unwrap_or_default()
        ));
        if let Some(message) = body["error"]["message"].as_str() {
            return Err(anyhow!("{message}"));
        }
        if !status.is_success() {
            return Err(anyhow!("trade site answered {status}"));
        }
        Ok(body)
    }

    pub fn get_text(&self, path: &str) -> Result<String> {
        let response = self.http.get(format!("{}/{path}", self.app)).send()?;
        if !response.status().is_success() {
            return Err(anyhow!("{path}: {}", response.status()));
        }
        Ok(response.text()?)
    }

    /// `api/trade2/data/<name>`, as text.
    pub fn trade_data(&self, name: &str) -> Result<String> {
        let response = self.http.get(self.api(&format!("data/{name}"))).send()?;
        if !response.status().is_success() {
            return Err(anyhow!("data/{name}: {}", response.status()));
        }
        Ok(response.text()?)
    }

    pub fn league(&self) -> Option<String> {
        let config: Value = serde_json::from_str(&self.get_text("config").ok()?).ok()?;
        // The app hands the file's text over as `{ "contents": "<json>" }`.
        let config: Value = match &config["contents"] {
            Value::String(text) => serde_json::from_str(text).ok()?,
            _ => config,
        };
        config["leagueId"].as_str().map(str::to_owned)
    }

    pub fn search(&self, league: &str, body: &Value) -> Result<Results> {
        let found = self.json(self.http.post(self.api(&format!("search/{}", encode(league)))).json(body))?;
        let id = found["id"].as_str().unwrap_or_default().to_owned();
        let total = found["total"].as_u64().unwrap_or(0);
        let ids: Vec<&str> = found["result"]
            .as_array()
            .map(|r| r.iter().filter_map(Value::as_str).take(FETCHED).collect())
            .unwrap_or_default();
        let web = web_page("search", league, body);
        let now = now();
        let mut listings = Vec::new();
        for (n, chunk) in ids.chunks(PER_FETCH).enumerate() {
            let fetched = self.http.get(self.api(&format!("fetch/{}?query={}", chunk.join(","), encode(&id))));
            match self.json(fetched) {
                Ok(fetched) => listings.extend(
                    fetched["result"].as_array().into_iter().flatten().filter(|l| l.is_object()).map(|l| listing(l, now)),
                ),
                // The first ten are enough to go on if the trade site says no to more.
                Err(error) if n > 0 => {
                    crate::log(&format!("second fetch: {error:#}"));
                    break;
                }
                Err(error) => return Err(error),
            }
        }
        Ok(Results { total, listings, web })
    }

    /// The exchange's current rates for the league (the figures change hourly).
    pub fn rates(&self, league: &str) -> Result<Rates> {
        let path = match league {
            "Standard" => "standard".to_owned(),
            "Hardcore" => "hardcore".to_owned(),
            other => encode(other),
        };
        let text = self.get_text(&format!("proxy/api.exiledexchange2.dev/proxy/{path}/overviewData.json"))?;
        let rates = Rates::parse(&serde_json::from_str(&text)?);
        if rates.per_divine("exalted").is_none() {
            return Err(anyhow!("no exchange rates for {league}"));
        }
        Ok(rates)
    }

    /// Bulk exchange offers for the item, paid in `have`, cheapest first.
    pub fn exchange(&self, league: &str, body: &Value) -> Result<Results> {
        let found = self.json(self.http.post(self.api(&format!("exchange/{}", encode(league)))).json(body))?;
        let total = found["total"].as_u64().unwrap_or(0);
        let web = web_page("exchange", league, &json!({ "exchange": body["query"] }));
        let now = now();
        let mut listings: Vec<Listing> = found["result"]
            .as_object()
            .map(|r| {
                r.values()
                    .filter(|o| o["listing"]["offers"].as_array().is_some_and(|a| a.len() == 1))
                    .map(|o| {
                        let listing = &o["listing"];
                        let offer = &listing["offers"][0];
                        let pay = offer["exchange"]["amount"].as_f64().unwrap_or(0.0);
                        let get = offer["item"]["amount"].as_f64().unwrap_or(1.0).max(f64::MIN_POSITIVE);
                        Listing {
                            price: Some(Price {
                                amount: pay / get,
                                currency: offer["exchange"]["currency"].as_str().unwrap_or_default().to_owned(),
                            }),
                            item_level: None,
                            age: listing["indexed"].as_str().and_then(|t| age(t, now)),
                            account: listing["account"]["lastCharacterName"]
                                .as_str()
                                .or(listing["account"]["name"].as_str())
                                .unwrap_or_default()
                                .to_owned(),
                            stock: offer["item"]["stock"].as_i64(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        listings.sort_by(|a, b| {
            let (a, b) = (a.price.as_ref().map_or(0.0, |p| p.amount), b.price.as_ref().map_or(0.0, |p| p.amount));
            a.total_cmp(&b)
        });
        listings.truncate(FETCHED);
        Ok(Results { total, listings, web })
    }
}

fn listing(result: &Value, now: u64) -> Listing {
    let listing = &result["listing"];
    let price = &listing["price"];
    Listing {
        price: price["amount"].as_f64().map(|amount| Price {
            amount,
            currency: price["currency"].as_str().unwrap_or_default().to_owned(),
        }),
        item_level: result["item"]["ilvl"].as_i64(),
        age: listing["indexed"].as_str().and_then(|t| age(t, now)),
        account: listing["account"]["lastCharacterName"]
            .as_str()
            .or(listing["account"]["name"].as_str())
            .unwrap_or_default()
            .to_owned(),
        stock: None,
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Seconds since an ISO time such as `2026-12-15T21:03:44Z`.
fn age(time: &str, now: u64) -> Option<u64> {
    let num = |range: std::ops::Range<usize>| time.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + hh * 3600 + mm * 60 + ss;
    u64::try_from(secs).ok().map(|t| now.saturating_sub(t))
}

/// Opens a page in the default browser.
pub fn open_in_browser(url: &str) {
    crate::log(&format!("open {url}"));
    // `explorer <url>` falls back to opening the Documents folder when it does not take
    // the argument as a URL (spaces in a league name, quoting); ShellExecute does not.
    let url = windows::core::HSTRING::from(url.replace(' ', "%20"));
    // ShellExecute can block for a moment while the browser starts: keep it off the UI.
    std::thread::spawn(move || {
        // SAFETY: both strings are valid, NUL-terminated and outlive the call.
        unsafe {
            windows::Win32::UI::Shell::ShellExecuteW(
                None,
                windows::core::w!("open"),
                &url,
                None,
                None,
                windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_of_an_iso_time() {
        // 2026-12-15T00:00:00Z is 1_797_292_800.
        assert_eq!(age("2026-12-15T00:00:00Z", 1_797_292_800 + 90), Some(90));
        assert_eq!(age("1970-01-01T00:01:00Z", 120), Some(60));
    }

    #[test]
    fn trade_site_pages() {
        assert_eq!(
            web_page("search", "Conquerors of Wraeclast", &json!({"query": {"type": "Vaal Cuirass"}})).as_deref(),
            Some(
                "https://www.pathofexile.com/trade2/search/poe2/Conquerors%20of%20Wraeclast\
                 ?q=%7B%22query%22%3A%7B%22type%22%3A%22Vaal%20Cuirass%22%7D%7D"
            ),
        );
    }

    #[test]
    fn rates_in_divines() {
        let json: Value = serde_json::from_str(
            r#"{"core":{"rates":{"exalted":200,"chaos":25},"primary":"divine"},
                "itemOverviews":[{"type":"Currency","lines":[{"id":"alch","primaryValue":0.005},{"id":"chaos","primaryValue":0.5}]},
                                 {"type":"UniqueArmour","lines":[{"id":"x","primaryValue":9}]}]}"#,
        )
        .unwrap();
        let rates = Rates::parse(&json);
        assert_eq!(rates.to_divines(400., "exalted"), Some(2.));
        // The core rates win over the overview's line for the same currency.
        assert_eq!(rates.per_divine("chaos"), Some(25.));
        assert_eq!(rates.to_divines(200., "alch"), Some(1.));
        assert_eq!(rates.to_divines(1., "x"), None);
        assert_eq!(rates.from_divines(3., "divine"), Some(3.));
    }

    #[test]
    fn exchange_items_by_name() {
        let json: Value = serde_json::from_str(
            r#"{"core":{"rates":{"exalted":200,"chaos":25},"primary":"divine"},
                "itemOverviews":[{"type":"Ritual","lines":[{"id":"omen-of-light","name":"Omen of Light","primaryValue":0.5}]},
                                 {"type":"UniqueArmours","lines":[{"name":"Mageblood","primaryValue":900}]}]}"#,
        )
        .unwrap();
        let rates = Rates::parse(&json);
        assert_eq!(rates.named("omen of LIGHT"), Some(0.5));
        assert_eq!(rates.named("Exalted Orb"), Some(1. / 200.));
        // Uniques are many items to a name: left out.
        assert_eq!(rates.named("Mageblood"), None);
        assert_eq!(rates.price(0.5), Some((100., "ex")));
        assert_eq!(rates.price(2.), Some((2., "div")));
    }

    #[test]
    fn league_names_are_encoded() {
        assert_eq!(encode("Conquerors of Wraeclast"), "Conquerors%20of%20Wraeclast");
    }
}
