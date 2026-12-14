//! Pattern visibility and annotations. Only consume the closed sample supplied by the caller.
use super::*;

pub(super) fn classify(shape: &Obj<'_>, p: &Dict<'_>) -> PyResult<()> {
    let name = shape.get_item("label")?.extract::<String>()?;
    let edges = shape.get_item("paths")?;
    let reversal = name.ends_with('顶') || name.ends_with('底');
    let last = edges.len()? - if reversal { 2 } else { 1 };
    let start = edges
        .get_item(0)?
        .get_item(0)?
        .get_item(0)?
        .extract::<usize>()?;
    let end = edges
        .get_item(last)?
        .get_item(1)?
        .get_item(0)?
        .extract::<usize>()?;
    let span = end.saturating_sub(start) + 1;
    let small = span < 13;
    let trend = name.ends_with("趋势线");
    let confirmed = shape
        .get_item("status")?
        .extract::<String>()?
        .starts_with("收盘突破");
    p.set_item("span", span)?;
    p.set_item(
        "group",
        if small {
            "局部"
        } else if trend {
            "趋势"
        } else {
            "结构"
        },
    )?;
    p.set_item("visible", !small && (trend || confirmed))?;
    Ok(())
}

struct Bar {
    o: f64,
    h: f64,
    l: f64,
    c: f64,
}
fn cup(r: &[Bar]) -> Option<(usize, usize, usize, Option<usize>)> {
    let n = r.len();
    if n < 31 {
        return None;
    }
    let mut ranges: Vec<_> = r.iter().map(|v| v.h - v.l).collect();
    ranges.sort_by(f64::total_cmp);
    let noise = ranges[n / 2];
    let mut plain = None;
    // Try recent right rims, preferring broad bowls. Reject sharp V recoveries.
    for right in (30.max(n.saturating_sub(17))..n).rev() {
        if r[right].h < r[right - 1].h || (right + 1 < n && r[right + 1].h > r[right].h) {
            continue;
        }
        for left in right.saturating_sub(140).max(6)..=right - 24 {
            if r[left].h < r[left - 1].h || r[left].h < r[left + 1].h {
                continue;
            }
            let width = right - left;
            let floor = (left + 1..right).min_by(|&i, &j| r[i].l.total_cmp(&r[j].l))?;
            if (floor - left).min(right - floor) * 4 < width {
                continue;
            }
            let rim = r[left].h.max(r[right].h);
            let depth = rim - r[floor].l;
            if depth <= 0.
                || depth < noise * 5.
                || (r[left].h - r[right].h).abs() > depth * 0.15
                || r[left].h - r[left - 6].c < depth * 0.25
                || r[left + 1..right].iter().any(|v| v.h > rim)
            {
                continue;
            }
            let bowl = &r[left..=right];
            if bowl
                .iter()
                .filter(|v| v.l <= r[floor].l + depth * 0.2)
                .count()
                * 3
                < width
            {
                continue;
            }
            let error = bowl
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let x = 2. * i as f64 / width as f64 - 1.;
                    ((v.c - r[floor].l) / depth - x * x).abs()
                })
                .sum::<f64>()
                / bowl.len() as f64;
            if error > 0.18 {
                continue;
            }
            if n - right <= 3 {
                // A breakout can resemble a second rim. Prefer the earlier
                // completed cup and handle over a new unfinished bowl.
                plain.get_or_insert((left, floor, right, None));
                continue;
            }
            if (n - 1 - right) * 2 > width {
                continue;
            }
            let handle = (right + 1..n).min_by(|&i, &j| r[i].l.total_cmp(&r[j].l))?;
            if r[handle].l < rim - depth * 0.5
                || r[right].h - r[handle].l < noise
                || r[right + 1..handle].iter().any(|v| v.c > rim)
            {
                continue;
            }
            return Some((left, floor, right, Some(handle)));
        }
    }
    plain
}
pub(super) fn extend<'py>(bars: &Obj<'py>, out: &List<'py>) -> PyResult<()> {
    let py = bars.py();
    let n = bars.len()?;
    if n < 3 {
        return Ok(());
    }
    let mut r = Vec::with_capacity(n);
    for row in bars.try_iter()? {
        let row = row?;
        let v = |k: usize| row.get_item(k)?.extract::<f64>();
        let b = Bar {
            o: v(1)?,
            h: v(2)?,
            l: v(3)?,
            c: v(4)?,
        };
        if [b.o, b.h, b.l, b.c]
            .iter()
            .any(|x| !x.is_finite() || x.abs() > 9e15)
        {
            return Ok(());
        }
        r.push(b);
    }
    let add = |name: &str,
               status: &str,
               evidence: &str,
               group: &str,
               span: usize,
               indices: &[(usize, usize)]|
     -> PyResult<()> {
        let p = PyDict::new(py);
        p.set_item("id", name)?;
        p.set_item("label", name)?;
        p.set_item("status", status)?;
        p.set_item("evidence", format!("{status} · {evidence}"))?;
        p.set_item("group", group)?;
        p.set_item("visible", false)?;
        p.set_item("span", span)?;
        let points = PyList::empty(py);
        for &(i, col) in indices {
            points.append(analysis_point(&bars.get_item(i)?, col)?)?;
        }
        let lines = PyList::empty(py);
        if indices.len() == 1 {
            lines.append(geometry("marker", &points)?)?;
        } else {
            for i in 1..indices.len() {
                lines.append(geometry(
                    "trend",
                    &PyList::new(py, [points.get_item(i - 1)?, points.get_item(i)?])?,
                )?)?;
            }
        }
        p.set_item("lines", lines)?;
        out.append(p)
    };
    if let Some((a, b, c, h)) = cup(&r) {
        let mut pts = vec![
            (a, 2),
            (a + (b - a) / 2, 4),
            (b, 3),
            (b + (c - b) / 2, 4),
            (c, 2),
        ];
        if let Some(i) = h {
            pts.push((i, 3));
            if i < n - 1 {
                pts.push((n - 1, 4));
            }
        }
        let rim = r[a].h.max(r[c].h);
        add(
            if h.is_some() { "杯柄形" } else { "杯形" },
            if h.is_some() && r[n - 1].c > rim {
                "收盘越过杯沿"
            } else {
                "候选"
            },
            &format!(
                "圆弧底，杯沿 {rim:.3}，杯底 {:.3}。仅按价格轮廓筛选。",
                r[b].l
            ),
            "结构",
            if h.is_some() { n - a } else { c - a + 1 },
            &pts,
        )?;
    }
    for i in (4.max(n.saturating_sub(12))..n).rev() {
        let (a, b) = (&r[i - 1], &r[i]);
        let up = a.c < a.o && b.c > b.o && b.o <= a.c && b.c >= a.o && a.c < r[i - 4].c;
        let down = a.c > a.o && b.c < b.o && b.o >= a.c && b.c <= a.o && a.c > r[i - 4].c;
        if (up || down)
            && (b.c - b.o).abs() > (a.c - a.o).abs()
            && (a.c - a.o).abs() >= (a.h - a.l) * 0.15
        {
            add(
                if up { "看涨吞没" } else { "看跌吞没" },
                "已收盘",
                "前段反向，后一根反色实体覆盖前一根实体，不要求覆盖影线。",
                "K 线",
                2,
                &[(i, if up { 3 } else { 2 })],
            )?;
            break;
        }
    }
    let w: Vec<_> = r.iter().map(|b| (b.h, b.l)).collect();
    for (i, col) in crate::analysis_strokes::recent_fractals(&w)? {
        add(
            if col == 2 { "顶分型" } else { "底分型" },
            "右侧已收线",
            "合并包含关系后，中间 K 线的高低点均高于或均低于两侧。分型不等于成笔。",
            "分型",
            3,
            &[(i, col)],
        )?;
    }
    Ok(())
}
