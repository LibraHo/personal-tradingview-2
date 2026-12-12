//! Versioned Tencent daily files. Both the listener and the embedded provider
//! inspect the entire raw series, so a bad overlapping page cannot advance coverage.
use chrono::{Datelike, NaiveDate};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq)]
pub struct Candle {
    pub prices: [f64; 4],
    pub volume: Option<f64>,
}
pub type Days = Vec<(i32, Candle)>;
pub struct Archive {
    pub days: Arc<Days>,
    pub last: String,
}

#[derive(Debug)]
pub enum Error {
    Invalid(String),
    // Python-specific date/number spelling or decoder diagnostic.
    Compatibility(PathBuf),
}

pub fn filename(directory: &Path, symbol: &str) -> Result<PathBuf, Error> {
    if symbol.len() != 9
        || !symbol.is_ascii()
        || !symbol.as_bytes()[3..].iter().all(u8::is_ascii_digit)
        || !matches!(
            &symbol[..6],
            "SH.600"
                | "SH.601"
                | "SH.603"
                | "SH.605"
                | "SH.688"
                | "SZ.000"
                | "SZ.001"
                | "SZ.002"
                | "SZ.003"
                | "SZ.300"
                | "SZ.301"
        )
    {
        return Err(Error::Invalid(
            "腾讯归档仅覆盖沪深主板、科创板和创业板样本股票".into(),
        ));
    }
    Ok(directory.join(format!(
        "{}{}.json",
        symbol[..2].to_ascii_lowercase(),
        &symbol[3..]
    )))
}

pub fn notice(day: &str) -> String {
    format!("腾讯离线归档截至 {day}，仅提供历史日线")
}

pub fn check_prices(day: NaiveDate, prices: [f64; 4]) -> Result<(), String> {
    let [open, high, low, close] = prices;
    if !prices.iter().all(|v| v.is_finite())
        || !(low > 0. && low <= open.min(close) && open.max(close) <= high)
    {
        return Err(format!("腾讯归档 {day} 价格无效"));
    }
    Ok(())
}

pub fn candle(day: NaiveDate, prices: [f64; 4], volume: Option<f64>) -> Result<Candle, String> {
    if volume.is_some_and(|v| !v.is_finite() || v < 0.) {
        return Err(format!("腾讯归档 {day} 成交量无效"));
    }
    Ok(Candle { prices, volume })
}

pub fn insert(
    days: &mut BTreeMap<i32, Candle>,
    day: NaiveDate,
    candle: Candle,
) -> Result<(), String> {
    if days
        .insert(day.num_days_from_ce(), candle)
        .is_some_and(|v| v != candle)
    {
        return Err(format!("腾讯归档 {day} 分页重叠的日线不一致"));
    }
    Ok(())
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_str().parse().ok(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(v) => Some(if *v { 1. } else { 0. }),
        _ => None,
    }
}

fn parse(path: &Path, bytes: &[u8]) -> Result<Days, Error> {
    let legacy = || Error::Compatibility(path.to_owned());
    let root: Value = serde_json::from_slice(bytes).map_err(|_| legacy())?;
    let pages = root
        .get("raw")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Invalid("腾讯归档缺少 raw 不复权日线".into()))?;
    let mut days = BTreeMap::new();
    for page in pages {
        let rows = page
            .as_array()
            .ok_or_else(|| Error::Invalid("腾讯归档日线分页格式无效".into()))?;
        for raw in rows {
            let row = raw
                .as_array()
                .filter(|r| r.len() >= 6)
                .ok_or_else(|| Error::Invalid("腾讯归档日线字段不完整".into()))?;
            let date = row[0].as_str().ok_or_else(legacy)?;
            let day = NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .ok()
                .filter(|d| d.year() > 0 && d.year() <= 9999 && d.to_string() == date)
                .ok_or_else(legacy)?;
            let price = |i: usize| number(&row[i]).ok_or_else(legacy);
            let prices = [price(1)?, price(3)?, price(4)?, price(2)?];
            // Report price errors before attempting to decode the volume.
            check_prices(day, prices).map_err(Error::Invalid)?;
            let volume = if row[5].is_null() || row[5] == "" {
                None
            } else {
                Some(price(5)?)
            };
            let candle = candle(day, prices, volume).map_err(Error::Invalid)?;
            insert(&mut days, day, candle).map_err(Error::Invalid)?;
        }
    }
    if days.is_empty() {
        return Err(Error::Invalid("腾讯归档缺少不复权日线记录".into()));
    }
    Ok(days.into_iter().collect())
}

#[derive(PartialEq)]
struct Version {
    path: PathBuf,
    modified: SystemTime,
    bytes: u64,
}
type Cache = Mutex<VecDeque<(Version, Arc<Days>)>>;
static CACHE: OnceLock<Cache> = OnceLock::new();

fn load(directory: &Path, symbol: &str) -> Result<Arc<Days>, Error> {
    let path = filename(directory, symbol)?;
    let io_error = |e: io::Error| {
        Error::Invalid(if e.kind() == io::ErrorKind::NotFound {
            format!("腾讯归档中没有 {symbol} 的日线文件")
        } else {
            format!("腾讯归档无法读取 {symbol} 的日线文件")
        })
    };
    let stat = fs::metadata(&path).map_err(io_error)?;
    if !stat.is_file() {
        return Err(Error::Invalid(format!(
            "腾讯归档无法读取 {symbol} 的日线文件"
        )));
    }
    let key = Version {
        path,
        modified: stat.modified().map_err(io_error)?,
        bytes: stat.len(),
    };
    let cache = CACHE.get_or_init(Cache::default);
    {
        let mut entries = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = entries.iter().position(|(v, _)| v == &key) {
            let entry = entries.remove(i).unwrap();
            let result = entry.1.clone();
            entries.push_front(entry);
            return Ok(result);
        }
    }
    // No lock while reading the file or parsing a new revision.
    let bytes = fs::read(&key.path).map_err(io_error)?;
    let days = Arc::new(parse(&key.path, &bytes)?);
    let mut entries = cache.lock().unwrap_or_else(|e| e.into_inner());
    entries.retain(|(v, _)| v != &key);
    entries.push_front((key, days.clone()));
    entries.truncate(16);
    Ok(days)
}

pub fn read(directory: &Path, symbol: &str) -> Result<Archive, Error> {
    let days = load(directory, symbol)?;
    let last = NaiveDate::from_num_days_from_ce_opt(days.last().unwrap().0)
        .unwrap()
        .to_string();
    Ok(Archive { days, last })
}
