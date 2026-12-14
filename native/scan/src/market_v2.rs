//! V2 analysis rules shared by drawing previews, reports and historical data checks.
use pyo3::prelude::*;

#[pyfunction]
pub fn overlaps(prices: Vec<f64>) -> Vec<(usize, f64, f64, i32)> {
    let mut out = Vec::new();
    for (i, legs) in prices.windows(4).enumerate() {
        let low = legs
            .windows(2)
            .map(|p| p[0].min(p[1]))
            .fold(f64::NEG_INFINITY, f64::max);
        let high = legs
            .windows(2)
            .map(|p| p[0].max(p[1]))
            .fold(f64::INFINITY, f64::min);
        if low >= high {
            continue;
        }
        let side = match prices.get(i + 4..i + 6) {
            Some([a, b]) if a > b && *b > high => 1,
            Some([a, b]) if a < b && *b < low => -1,
            _ => 0,
        };
        out.push((i, low, high, side));
    }
    out
}

#[pyfunction]
pub fn chan_momentum(close: Vec<f64>) -> Vec<f64> {
    let mut fast = close.first().copied().unwrap_or_default();
    let mut slow = fast;
    let mut signal = 0.;
    close
        .into_iter()
        .map(|v| {
            fast += 2. / 13. * (v - fast);
            slow += 2. / 27. * (v - slow);
            signal += 0.2 * (fast - slow - signal);
            fast - slow - signal
        })
        .collect()
}

#[pyfunction]
pub fn sample_issues(
    times: Vec<i64>,
    period: &str,
    us: bool,
    stale: bool,
    minimum: usize,
) -> Vec<String> {
    let mut issues = Vec::new();
    if stale {
        issues.push("行情缓存过期".into())
    }
    if times.len() < minimum {
        issues.push(format!("只有 {} 根，期望至少 {} 根", times.len(), minimum))
    }
    if times.windows(2).any(|t| t[1] <= t[0]) {
        issues.push("时间重复或倒序".into())
    }
    if let Some(step) = period.strip_suffix('m').and_then(|v| v.parse::<i64>().ok()) {
        let mut missing = 0;
        for t in times.windows(2) {
            let (a, b) = (t[0], t[1]);
            // Only flag holes within one continuous regular session. US UTC offset
            // is supplied by the host via exchange-local wall clock timestamps.
            let minute = |s: i64| s.rem_euclid(86400) / 60;
            let (x, y) = (minute(a), minute(b));
            if a / 86400 != b / 86400 || y - x <= step {
                continue;
            }
            if (us && x >= 570 && y <= 960)
                || (!us && ((x >= 570 && y <= 690) || (x >= 780 && y <= 900)))
            {
                missing += 1
            }
        }
        if missing > 0 {
            issues.push(format!("常规交易时段有 {missing} 处疑似缺口"))
        }
    }
    issues
}

#[pyfunction]
pub fn flow_totals(values: Vec<Option<f64>>) -> (f64, usize) {
    values
        .into_iter()
        .flatten()
        .filter(|v| v.is_finite() && *v >= 0.)
        .fold((0., 0), |(s, n), v| (s + v, n + 1))
}

#[pyfunction]
pub fn volume_signal(volume: f64, base: f64, body: f64, edge: f64, change: f64) -> &'static str {
    let ratio = volume / base;
    if volume == 0. {
        "无成交"
    } else if ratio >= 1.5 && (body <= 0.35 || (0.3..=0.7).contains(&edge)) {
        "放量分歧"
    } else if ratio >= 1. && body >= 0.6 && edge >= 0.8 && change > 0. {
        "看多一致"
    } else if ratio >= 1. && body >= 0.6 && edge <= 0.2 && change < 0. {
        "看空一致"
    } else if ratio <= 0.65 {
        "缩量观望"
    } else {
        "中性"
    }
}

#[pyfunction]
pub fn daily_returns(descending: Vec<Option<f64>>) -> Vec<Option<f64>> {
    descending.iter().enumerate().map(|(i,v)|{
        let current=(*v)?;
        let prior=(*descending.get(i+1)?)?;
        (prior>0. && current>0. && current.is_finite() && prior.is_finite())
            .then(||(current/prior-1.)*100.)
    }).collect()
}

#[pyfunction]
pub fn relative_flow(values: Vec<Option<f64>>, amount: Option<f64>) -> (Option<f64>, Option<f64>) {
    let Some(v) = amount else { return (None, None) };
    let prev = values
        .first()
        .copied()
        .flatten()
        .filter(|n| *n > 0.)
        .map(|n| v / n - 1.);
    let total = values.iter().copied().sum::<Option<f64>>();
    (
        prev,
        total
            .filter(|n| *n > 0. && values.len() == 5)
            .map(|n| v * 5. / n),
    )
}

#[pyfunction]
pub fn chan_zones(prices: Vec<f64>) -> Vec<(usize, usize, f64, f64)> {
    let mut zones = Vec::new();
    let mut end = 0;
    for (i, lo, hi, _) in overlaps(prices.clone()) {
        if i < end {
            continue;
        }
        end = i + 3;
        while end + 1 < prices.len()
            && prices[end].min(prices[end + 1]) <= hi
            && prices[end].max(prices[end + 1]) >= lo
        {
            end += 1
        }
        zones.push((i, end, lo, hi));
    }
    zones
}

type Signal = (usize, String, Option<f64>, Option<f64>);
#[pyfunction]
pub fn chan_signals(
    prices: Vec<f64>,
    zones: Vec<(usize, usize, f64, f64)>,
    indices: Vec<usize>,
    hist: Vec<f64>,
) -> Vec<Signal> {
    let mut out = Vec::new();
    if indices.len() != prices.len() || indices.windows(2).any(|v| v[0] >= v[1]) {
        return out;
    }
    for (n, &(start, j, lo, hi)) in zones.iter().enumerate() {
        if j >= prices.len() || start > j {
            continue;
        }
        for (sign, label) in [(1., "买"), (-1., "卖")] {
            let p = |k: usize| prices[k] * sign;
            let top = (sign * lo).max(sign * hi);
            let bottom = (sign * lo).min(sign * hi);
            if j + 1 < prices.len() && p(j) > top && top < p(j + 1) && p(j + 1) < p(j) {
                out.push((j + 1, format!("三{label}"), None, Some(sign * top)));
            }
            if n == 0 || (sign * zones[n - 1].2).min(sign * zones[n - 1].3) <= top {
                continue;
            }
            let area = |k: usize| {
                hist.iter()
                    .take(indices[k].saturating_add(1))
                    .skip(indices[k - 1].saturating_add(1))
                    .map(|x| (-sign * x).max(0.))
                    .sum::<f64>()
            };
            for k in start + 3..=j {
                if indices[k - 3] < 26 || p(k) >= bottom.min(p(k - 1)).min(p(k - 2)) {
                    continue;
                }
                let (a, b) = (area(k - 2), area(k));
                if b > 0. && b < a {
                    out.push((k, format!("一{label}"), Some(b / a), None));
                    if k + 2 < prices.len() && p(k) < p(k + 2) && p(k + 2) < p(k + 1) {
                        out.push((k + 2, format!("二{label}"), None, Some(prices[k])));
                    }
                }
            }
        }
    }
    out.sort_by_key(|signal| signal.0);
    out
}

/// The labels describe a historical pivot. It is only observable after a
/// subsequent opposite stroke. An intervening wick can invalidate it earlier.
#[pyfunction]
pub fn signal_state(
    bars: Vec<(i64, f64, f64)>,
    pivot: usize,
    buy: bool,
    level: f64,
    has_opposite: bool,
    stale: bool,
    has_basis: bool,
) -> (&'static str, Option<i64>) {
    if !has_basis || pivot >= bars.len() || !level.is_finite() {
        return ("unverified", None);
    }
    let crossed = |row: &&(i64, f64, f64)| if buy { row.2 <= level } else { row.1 >= level };
    if let Some(row) = bars.iter().skip(pivot + 1).find(crossed) {
        return ("invalid", Some(row.0));
    }
    if stale {
        return ("stale", None);
    }
    if !has_opposite {
        return ("pending", None);
    }
    ("candidate", None)
}
