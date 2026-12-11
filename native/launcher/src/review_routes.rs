//! Browser and scoped journal reads share the persisted review projections.
use crate::{
    http_reply::{boolean, Reply},
    legacy_json::{self, Encoding},
};
use chrono::{Datelike, Duration, NaiveDate};
use indexmap::IndexMap;
use nas_market_storage::review;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{borrow::Cow, path::Path};

pub enum Route {
    Ledger(crate::ledger_routes::Route),
    Dashboard,
    Rules,
    Days,
    Day(String),
    Week(String),
}
impl Route {
    pub fn parse(path: &str, agent: bool) -> Option<Self> {
        if let Some(route) = crate::ledger_routes::Route::parse(path) {
            return Some(Self::Ledger(route));
        }
        Some(match path {
            "dashboard" => Self::Dashboard,
            "rules" if agent => Self::Rules,
            "days" if agent => Self::Days,
            p if agent => {
                let (kind, day) = p.split_once('/')?;
                if day.is_empty() || day.contains('/') {
                    return None;
                }
                match kind {
                    "days" => Self::Day(day.into()),
                    "weeks" => Self::Week(day.into()),
                    _ => return None,
                }
            }
            _ => return None,
        })
    }
}
pub(super) fn date(value: &str) -> Result<NaiveDate, Reply> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .filter(|d| (2000..=2099).contains(&d.year()) && d.to_string() == value)
        .ok_or_else(|| Reply::detail(422, "日期须为 2000 至 2099 年间有效的 YYYY-MM-DD"))
}
pub(super) fn monday(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday().into())
}
pub(super) fn json_reply(data: &Value) -> Reply {
    let raw = serde_json::value::to_raw_value(data).expect("JSON value");
    let mut json = String::new();
    if legacy_json::encode(&raw, &mut json, 0, Encoding::SettingResponse).is_none() {
        json = raw.get().to_owned()
    }
    Reply { code: 200, json }
}
enum Query<'a> {
    Rules(Option<bool>),
    Days {
        single: bool,
        from: &'a str,
        to: &'a str,
        before: &'a str,
        limit: usize,
    },
    Dashboard {
        day: NaiveDate,
        week_only: bool,
    },
}
impl Route {
    fn query<'a>(
        &'a self,
        fields: &'a IndexMap<Cow<'_, str>, Cow<'_, str>>,
    ) -> Option<Result<Query<'a>, Reply>> {
        let get = |k: &str| fields.get(k).map(|s| s.as_ref());
        Some(Ok(match self {
            Route::Rules => Query::Rules(match get("active") {
                Some(s) => Some(boolean(s)?),
                None => None,
            }),
            Route::Days => {
                let limit: usize = get("limit")
                    .unwrap_or("20")
                    .parse()
                    .ok()
                    .filter(|n| (1..=100).contains(n))?;
                for s in [get("start"), get("end"), get("before")]
                    .into_iter()
                    .flatten()
                {
                    if let Err(e) = date(s) {
                        return Some(Err(e));
                    }
                }
                let from = get("start").unwrap_or("2000-01-01");
                let to = get("end").unwrap_or("2099-12-31");
                if from > to {
                    return Some(Err(Reply::detail(422, "起始日期不能晚于结束日期")));
                }
                Query::Days {
                    single: false,
                    from,
                    to,
                    before: get("before").unwrap_or("2100-01-01"),
                    limit,
                }
            }
            Route::Day(s) => {
                if let Err(e) = date(s) {
                    return Some(Err(e));
                }
                Query::Days {
                    single: true,
                    from: s,
                    to: s,
                    before: "2100-01-01",
                    limit: 1,
                }
            }
            route => {
                let (s, week_only) = match route {
                    Route::Week(s) => (s.as_str(), true),
                    _ => (get("day")?, false),
                };
                match date(s) {
                    Ok(day) => Query::Dashboard { day, week_only },
                    Err(e) => return Some(Err(e)),
                }
            }
        }))
    }
    pub fn read(
        &self,
        path: &Path,
        db: &mut Connection,
        query: &str,
    ) -> rusqlite::Result<Option<Reply>> {
        let fields: IndexMap<_, _> = form_urlencoded::parse(query.as_bytes()).collect();
        let Some(market) = fields
            .get("market")
            .map(|s| s.as_ref())
            .filter(|s| matches!(*s, "CN" | "US"))
        else {
            return Ok(None);
        };
        if let Self::Ledger(route) = self {
            return route.read(path, db, market, &fields).unwrap_or(Ok(None));
        }
        let action = match self.query(&fields) {
            Some(Ok(q)) => q,
            Some(Err(reply)) => return Ok(Some(reply)),
            None => return Ok(None),
        };
        review::ensure_schema(db)?;
        let data = match action {
            Query::Rules(active) => {
                review::list_rules(path, market, active)?.map(|items| json!({"items":items}))
            }
            Query::Days {
                single,
                from,
                to,
                before,
                limit,
            } => {
                let Some(page) = review::day_page(path, market, from, to, before, limit)? else {
                    return Ok(None);
                };
                if single {
                    let Some(item) = page["items"].get(0) else {
                        return Ok(Some(Reply::detail(404, "此日期尚未复盘")));
                    };
                    Some(item.clone())
                } else {
                    Some(page)
                }
            }
            Query::Dashboard { day, week_only } => {
                let monday = monday(day);
                let month = day.with_day(1).unwrap();
                let end_month =
                    (month + Duration::days(32)).with_day(1).unwrap() - Duration::days(1);
                let data = review::dashboard(
                    path,
                    market,
                    review::Window {
                        day: &day.to_string(),
                        start: &monday.to_string(),
                        end: &(monday + Duration::days(6)).to_string(),
                        previous: &(monday - Duration::days(7)).to_string(),
                        month_start: &month.to_string(),
                        month_end: &end_month.to_string(),
                    },
                )?;
                data.map(|mut value| {
                    if week_only {
                        let fields = [
                            "market",
                            "week_start",
                            "week_end",
                            "weekly",
                            "previous_weekly",
                            "stats",
                        ];
                        value
                            .as_object_mut()
                            .unwrap()
                            .retain(|key, _| fields.contains(&key.as_str()));
                    }
                    value
                })
            }
        };
        Ok(data.map(|v| json_reply(&v)))
    }
}
