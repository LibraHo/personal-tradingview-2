//! Exact scalar calculations for advanced indicators when ordinary OHLCV vectorization
//! cannot retain the source types. Every output uses only the current bar and past values.
use crate::advanced_numeric::{advanced_aroon, advanced_kdj_signals, advanced_wma};
use crate::basic_indicators::pair;
use crate::extra_numeric::{column, extra_average, extra_extreme, extra_rolling_sum, map};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
    IntoPyObjectExt,
};

type Obj<'py> = Bound<'py, PyAny>;
type List<'py> = Bound<'py, PyList>;
struct Series<'a, 'py> {
    app: &'a Obj<'py>,
    bars: &'a Obj<'py>,
    p: &'a Obj<'py>,
    close: List<'py>,
    high: List<'py>,
    low: List<'py>,
}
impl<'py> Series<'_, 'py> {
    fn py(&self) -> Python<'py> {
        self.app.py()
    }
    fn none(&self) -> Obj<'py> {
        self.py().None().into_bound(self.py())
    }
    fn int(&self, x: i64) -> PyResult<Obj<'py>> {
        x.into_bound_py_any(self.py())
    }
    fn field(&self, key: &str) -> PyResult<Obj<'py>> {
        self.p.get_item(key)
    }
    fn ema(&self, values: &Obj<'py>, n: &Obj<'py>) -> PyResult<Obj<'py>> {
        self.app.call_method1("ema", (values, n))
    }
    fn main(&self, label: &str, v: impl IntoPyObject<'py>) -> PyResult<Bound<'py, PyDict>> {
        let out = PyDict::new(self.py());
        out.set_item(label, v)?;
        Ok(out)
    }

    fn kdj(&self, n: &Obj<'py>, signals: bool) -> PyResult<Bound<'py, PyDict>> {
        let hi = extra_extreme(&self.high, n, true)?;
        let lo = extra_extreme(&self.low, n, false)?;
        let (mut k, mut d) = (self.int(50)?, self.int(50)?);
        let (ks, ds, js) = (
            PyList::empty(self.py()),
            PyList::empty(self.py()),
            PyList::empty(self.py()),
        );
        let hundred = self.int(100)?;
        for (i, x) in self.close.iter().enumerate() {
            let top = hi.get_item(i)?;
            if top.is_none() {
                for line in [&ks, &ds, &js] {
                    line.append(self.none())?;
                }
                continue;
            }
            let bottom = lo.get_item(i)?;
            let raw = if top.eq(&bottom)? {
                self.int(50)?
            } else {
                hundred.mul(x.sub(&bottom)?)?.div(top.sub(bottom)?)?
            };
            k = k.add(raw.sub(&k)?.div(self.field("smoothK")?)?)?;
            d = d.add(k.sub(&d)?.div(self.field("smoothD")?)?)?;
            ks.append(&k)?;
            ds.append(&d)?;
            js.append(self.int(3)?.mul(&k)?.sub(self.int(2)?.mul(&d)?)?)?;
        }
        if signals {
            return advanced_kdj_signals(&ks, &ds);
        }
        let out = self.main("k", &ks)?;
        out.set_item("d", ds)?;
        out.set_item("j", js)?;
        Ok(out)
    }

    fn money_flow(&self, n: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let tp = map(self.bars, |_, b| {
            b.get_item("high")?
                .add(b.get_item("low")?)?
                .add(b.get_item("close")?)?
                .div(3)
        })?;
        let flow = |positive| -> PyResult<List<'py>> {
            let values = map(&tp, |i, x| {
                if i == 0 {
                    return Ok(self.none());
                }
                let prior = tp.get_item(i - 1)?;
                if if positive { x.gt(prior)? } else { x.lt(prior)? } {
                    x.mul(self.bars.get_item(i)?.get_item("volume")?)
                } else {
                    self.int(0)
                }
            })?;
            extra_rolling_sum(&values, n)
        };
        let (pos, neg) = (flow(true)?, flow(false)?);
        let hundred = self.int(100)?;
        self.main(
            "main",
            &pair(&pos, &neg, |x, y| {
                if x.is_none() || (!x.is_truthy()? && !y.is_truthy()?) {
                    Ok(self.none())
                } else if !y.is_truthy()? {
                    Ok(hundred.clone())
                } else {
                    hundred.sub(hundred.div(self.int(1)?.add(x.div(y)?)?)?)
                }
            })?,
        )
    }

    fn stochastic_rsi(&self, n: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let rsi = self.field("rsiPeriod")?;
        let values = self.app.call_method1("rsi", (&self.close, &rsi))?;
        let window = n.extract::<usize>()?;
        let warmup = rsi.extract::<usize>()? + window - 1;
        let builtins = self.py().import("builtins")?;
        let list = values.downcast::<PyList>()?;
        let raw = map(&values, |i, x| {
            if x.is_none() || i < warmup {
                return Ok(self.none());
            }
            let slice = list.get_slice(i + 1 - window, i + 1);
            let hi = builtins.call_method1("max", (&slice,))?;
            let lo = builtins.call_method1("min", (slice,))?;
            if hi.eq(&lo)? {
                Ok(self.none())
            } else {
                self.int(100)?.mul(x.sub(&lo)?)?.div(hi.sub(lo)?)
            }
        })?;
        let k = extra_average(&raw, &self.field("smoothK")?)?;
        let out = self.main("k", &k)?;
        out.set_item("d", extra_average(&k, &self.field("smoothD")?)?)?;
        Ok(out)
    }

    fn hull(&self, n: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let size = n.extract::<usize>()?;
        let half = advanced_wma(&self.close, &self.int((size / 2).max(1) as i64)?)?;
        let full = advanced_wma(&self.close, n)?;
        let values = map(&full, |i, x| {
            if x.is_none() {
                Ok(self.none())
            } else {
                self.int(2)?.mul(half.get_item(i)?)?.sub(x)
            }
        })?;
        let width = ((size as f64).sqrt() + 0.5) as i64;
        self.main("main", &advanced_wma(&values, &self.int(width.max(1))?)?)
    }

    fn multiple_ema(&self, name: &str, n: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let a = self.ema(&self.close, n)?;
        let b = self.ema(&a, n)?;
        let triple = self.ema(&b, n)?;
        let two = self.int(2)?;
        let three = self.int(3)?;
        if name == "DEMA" {
            return self.main("main", &pair(&a, &b, |x, y| two.mul(x)?.sub(y))?);
        }
        if name == "TEMA" {
            let values = PyList::empty(self.py());
            for ((x, y), z) in a.try_iter()?.zip(b.try_iter()?).zip(triple.try_iter()?) {
                values.append(three.mul(x?)?.sub(three.mul(y?)?)?.add(z?)?)?;
            }
            return self.main("main", &values);
        }
        let main = map(&triple, |i, x| {
            if i == 0 {
                return Ok(self.none());
            }
            let prev = triple.get_item(i - 1)?;
            if prev.is_truthy()? {
                self.int(100)?.mul(x.sub(&prev)?)?.div(prev)
            } else {
                Ok(self.none())
            }
        })?;
        let out = self.main("main", &main)?;
        out.set_item("signal", self.ema(&main, &self.field("signal")?)?)?;
        Ok(out)
    }

    fn oscillator(&self, name: &str, n: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        if name == "AO" {
            let mid = map(self.bars, |_, b| {
                b.get_item("high")?.add(b.get_item("low")?)?.div(2)
            })?;
            let fast = extra_average(&mid, &self.field("fast")?)?;
            let slow = extra_average(&mid, &self.field("slow")?)?;
            return self.main(
                "hist",
                &pair(&fast, &slow, |x, y| {
                    if y.is_none() {
                        Ok(self.none())
                    } else {
                        x.sub(y)
                    }
                })?,
            );
        }
        if name == "BIAS" {
            let averages = extra_average(&self.close, n)?;
            return self.main(
                "main",
                &pair(&self.close, &averages, |x, y| {
                    if y.is_truthy()? {
                        self.int(100)?.mul(x.sub(&y)?)?.div(y)
                    } else {
                        Ok(self.none())
                    }
                })?,
            );
        }
        let fast = self.ema(&self.close, &self.field("fast")?)?;
        let slow = self.ema(&self.close, &self.field("slow")?)?;
        let main = pair(&fast, &slow, |x, y| {
            if y.is_truthy()? {
                self.int(100)?.mul(x.sub(&y)?)?.div(y)
            } else {
                Ok(self.none())
            }
        })?;
        let signal = self.ema(&main, &self.field("signal")?)?;
        let out = self.main("main", &main)?;
        out.set_item("signal", &signal)?;
        out.set_item(
            "hist",
            pair(&main, &signal, |x, y| {
                if x.is_none() || y.is_none() {
                    Ok(self.none())
                } else {
                    x.sub(y)
                }
            })?,
        )?;
        Ok(out)
    }

    fn trend(&self, name: &str, n: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let multiplier = self.field("multiplier")?;
        if name == "KC" {
            let middle = self.ema(&self.close, n)?;
            let ranges = self
                .app
                .call_method1("atr", (self.bars, self.field("atrPeriod")?))?;
            let out = self.main("mid", &middle)?;
            for (label, upper) in [("upper", true), ("lower", false)] {
                out.set_item(
                    label,
                    pair(&middle, &ranges, |x, y| {
                        if y.is_none() {
                            return Ok(self.none());
                        }
                        let amount = multiplier.mul(y)?;
                        if upper {
                            x.add(amount)
                        } else {
                            x.sub(amount)
                        }
                    })?,
                )?;
            }
            return Ok(out);
        }
        let ranges = self.app.call_method1("atr", (self.bars, n))?;
        let main = PyList::empty(self.py());
        let direction = PyList::empty(self.py());
        let mut upper = self.int(0)?;
        let mut lower = self.int(0)?;
        let (mut up, mut ready) = (false, false);
        for i in 0..self.bars.len()? {
            let a = ranges.get_item(i)?;
            if a.is_none() {
                main.append(self.none())?;
                direction.append(self.none())?;
                continue;
            }
            let mid = || self.high.get_item(i)?.add(self.low.get_item(i)?)?.div(2);
            let bu = mid()?.add(multiplier.mul(&a)?)?;
            let bl = mid()?.sub(multiplier.mul(&a)?)?;
            if ready {
                if bu.lt(&upper)? || self.close.get_item(i - 1)?.gt(&upper)? {
                    upper = bu;
                }
                if bl.gt(&lower)? || self.close.get_item(i - 1)?.lt(&lower)? {
                    lower = bl;
                }
                let current = self.close.get_item(i)?;
                up = if up {
                    !current.lt(&lower)?
                } else {
                    current.gt(&upper)?
                };
            } else {
                upper = bu;
                lower = bl;
                ready = true;
            }
            main.append(if up { &lower } else { &upper })?;
            direction.append(if up { 1 } else { -1 })?;
        }
        let out = self.main("main", &main)?;
        out.set_item("direction", direction)?;
        Ok(out)
    }

    fn sar(&self) -> PyResult<Bound<'py, PyDict>> {
        let count = self.bars.len()?;
        let main = PyList::new(self.py(), (0..count).map(|_| self.none()))?;
        if count < 2 {
            return self.main("main", &main);
        }
        let mut up = self.close.get_item(1)?.gt(self.close.get_item(0)?)?;
        let mut value = if up {
            self.low.get_item(0)?
        } else {
            self.high.get_item(0)?
        };
        let mut ep = if up {
            self.high.get_item(1)?
        } else {
            self.low.get_item(1)?
        };
        let mut af = self.field("start")?;
        let builtins = self.py().import("builtins")?;
        main.set_item(1, &value)?;
        for i in 2..count {
            value = value.add(af.mul(ep.sub(&value)?)?)?;
            let (support, extreme) = if up {
                (&self.low, &self.high)
            } else {
                (&self.high, &self.low)
            };
            let reverse = if up {
                value.gt(support.get_item(i)?)?
            } else {
                value.lt(support.get_item(i)?)?
            };
            if reverse {
                value = builtins
                    .call_method1(if up { "max" } else { "min" }, (&ep, extreme.get_item(i)?))?;
                ep = support.get_item(i)?;
                af = self.field("start")?;
                up = !up;
            } else {
                value = builtins.call_method1(
                    if up { "min" } else { "max" },
                    (&value, support.get_item(i - 1)?, support.get_item(i - 2)?),
                )?;
                let x = extreme.get_item(i)?;
                if if up { x.gt(&ep)? } else { x.lt(&ep)? } {
                    ep = x;
                    af = builtins.call_method1(
                        "min",
                        (self.field("maximum")?, af.add(self.field("increment")?)?),
                    )?;
                }
            }
            main.set_item(i, &value)?;
        }
        self.main("main", &main)
    }

    fn volume(&self, name: &str) -> PyResult<Bound<'py, PyDict>> {
        let mut total = self.int(0)?;
        if name == "PVT" {
            let values = map(&self.close, |i, x| {
                if i == 0 {
                    return self.int(0);
                }
                let prior = self.close.get_item(i - 1)?;
                if !prior.is_truthy()? {
                    return Ok(self.none());
                }
                total = total.add(
                    x.sub(&prior)?
                        .div(prior)?
                        .mul(self.bars.get_item(i)?.get_item("volume")?)?,
                )?;
                Ok(total.clone())
            })?;
            return self.main("main", &values);
        }
        let series = map(self.bars, |_, b| {
            let flat = b.get_item("high")?.eq(b.get_item("low")?)?;
            if name == "BOP" {
                if flat {
                    return self.int(0);
                }
                return b
                    .get_item("close")?
                    .sub(b.get_item("open")?)?
                    .div(b.get_item("high")?.sub(b.get_item("low")?)?);
            }
            let change = if flat {
                self.int(0)?
            } else {
                self.int(2)?
                    .mul(b.get_item("close")?)?
                    .sub(b.get_item("high")?)?
                    .sub(b.get_item("low")?)?
                    .div(b.get_item("high")?.sub(b.get_item("low")?)?)?
                    .mul(b.get_item("volume")?)?
            };
            total = total.add(change)?;
            Ok(total.clone())
        })?;
        if name != "CHO" {
            return self.main("main", &series);
        }
        let fast = self.ema(&series, &self.field("fast")?)?;
        let slow = self.ema(&series, &self.field("slow")?)?;
        self.main("main", &pair(&fast, &slow, |x, y| x.sub(y))?)
    }

    fn bands(&self, name: &str, n: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        let ma = extra_average(&self.close, n)?;
        let builtins = self.py().import("builtins")?;
        let sqrt = self.py().import("math")?.getattr("sqrt")?;
        let epsilon = f64::EPSILON.into_bound_py_any(self.py())?;
        let width = n.extract::<usize>()?;
        let values = map(&self.close, |i, x| {
            let mid = ma.get_item(i)?;
            if mid.is_none() {
                return Ok(self.none());
            }
            let squares = map(&self.close.get_slice(i + 1 - width, i + 1), |_, v| {
                v.sub(&mid)?.pow(2, self.none())
            })?;
            let sd = sqrt.call1((builtins.call_method1("sum", (squares,))?.div(n)?,))?;
            let span = self.int(2)?.mul(self.field("stddev")?)?.mul(&sd)?;
            if name == "BBW" {
                return if mid.is_truthy()? {
                    span.div(mid)?.mul(100)
                } else {
                    Ok(self.none())
                };
            }
            let scale = builtins.call_method1("max", (1, x.abs()?, mid.abs()?))?;
            if sd.le(epsilon.mul(scale)?.mul(8)?)? {
                Ok(self.none())
            } else {
                x.sub(mid)?.add(span.div(2)?)?.div(span)
            }
        })?;
        self.main("main", &values)
    }
}

#[pyfunction]
pub fn advanced_scalar_lines<'py>(
    app: &Obj<'py>,
    bars: &Obj<'py>,
    name: &str,
    p: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let series = Series {
        app,
        bars,
        p,
        close: column(bars, "close")?,
        high: column(bars, "high")?,
        low: column(bars, "low")?,
    };
    let n = p.call_method1("get", ("period",))?;
    match name {
        "EXPMA" => {
            let out = PyDict::new(bars.py());
            for key in ["fast", "slow"] {
                let n = series.field(key)?;
                out.set_item(format!("EMA{}", n.str()?), series.ema(&series.close, &n)?)?;
            }
            Ok(out)
        }
        "KDJ" | "KDJ_CANDLE" => series.kdj(&n, name == "KDJ_CANDLE"),
        "MFI" => series.money_flow(&n),
        "STOCHRSI" => series.stochastic_rsi(&n),
        "HMA" => series.hull(&n),
        "DEMA" | "TEMA" | "TRIX" => series.multiple_ema(name, &n),
        "PPO" | "AO" | "BIAS" => series.oscillator(name, &n),
        "KC" | "SUPERTREND" => series.trend(name, &n),
        "SAR" => series.sar(),
        "PVT" | "BOP" | "ADL" | "CHO" => series.volume(name),
        "BBW" | "BBP" => series.bands(name, &n),
        _ => advanced_aroon(
            bars,
            &series.high,
            &series.low,
            n.extract()?,
            &app.getattr("native_aroon")?,
        ),
    }
}
