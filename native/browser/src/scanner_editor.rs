//! Scanner editor metadata. Keep ordered arrays across the JSON boundary:
//! parameter order also appears in saved condition details.
use crate::{
    indicator_controls::PERIODS,
    scan_panel::{items, string},
};
use serde_json::{json, Value};

fn entry(name: &str, label: &str, lines: &[&str], params: &[(&str, u16)]) -> Value {
    json!({"name":name,"label":label,"lines":lines,"params":params,"line":lines.first().copied().unwrap_or_default()})
}

pub(super) fn view(d: &Value) -> Value {
    let mut catalog = vec![
        entry(
            "PRICE",
            "价格 / 成交量",
            &["close", "open", "high", "low", "volume"],
            &[],
        ),
        entry("NUMBER", "固定数值", &[], &[]),
        entry("SMA", "MA 均线", &["main"], &[("period", 20)]),
        entry("EMA", "EMA 指数均线", &["main"], &[("period", 20)]),
        entry(
            "SIXPULSE",
            "六脉",
            &["REDS", "GREENS", "MACD", "KDJ", "RSI", "LWR", "BBI", "MTM"],
            &[
                ("fast", 8),
                ("slow", 13),
                ("signal", 5),
                ("kdjPeriod", 8),
                ("smoothK", 3),
                ("smoothD", 3),
                ("rsiFast", 5),
                ("rsiSlow", 13),
                ("lwrPeriod", 13),
                ("lwrSmooth1", 3),
                ("lwrSmooth2", 3),
                ("bbi1", 3),
                ("bbi2", 6),
                ("bbi3", 12),
                ("bbi4", 24),
                ("mtmFast", 5),
                ("mtmFastSmooth", 3),
                ("mtmSlow", 13),
                ("mtmSlowSmooth", 8),
            ],
        ),
        entry("MFI", "MFI 资金流量", &["main"], &[("period", 14)]),
        entry(
            "KC",
            "肯特纳通道",
            &["upper", "mid", "lower"],
            &[("period", 20), ("atrPeriod", 10), ("multiplier", 2)],
        ),
        entry(
            "TRIX",
            "TRIX",
            &["main", "signal"],
            &[("period", 15), ("signal", 9)],
        ),
        entry(
            "PPO",
            "PPO",
            &["main", "signal", "hist"],
            &[("fast", 12), ("slow", 26), ("signal", 9)],
        ),
        entry("AROON", "Aroon", &["up", "down"], &[("period", 25)]),
        entry("AO", "AO 动量", &["hist"], &[("fast", 5), ("slow", 34)]),
        entry(
            "KDJ",
            "KDJ",
            &["k", "d", "j"],
            &[("period", 9), ("smoothK", 3), ("smoothD", 3)],
        ),
        entry(
            "MACD",
            "MACD",
            &[
                "macd",
                "signal",
                "hist",
                "顶部钝化",
                "底部钝化",
                "顶部结构",
                "底部结构",
                "顶部钝化消失",
                "底部钝化消失",
                "顶背离",
                "底背离",
            ],
            &[("fast", 12), ("slow", 26), ("signal", 9)],
        ),
        entry("RSI", "RSI", &["main"], &[("period", 14)]),
        entry(
            "BOLL",
            "布林带",
            &["upper", "mid", "lower"],
            &[("period", 20), ("stddev", 2)],
        ),
        entry(
            "VOLUME",
            "成交量",
            &["volume", "average"],
            &[("period", 20)],
        ),
        entry(
            "DMI",
            "DMI / ADX",
            &["plus_di", "minus_di", "adx"],
            &[("period", 14)],
        ),
        entry(
            "VORTEX",
            "Vortex · 涡旋指标",
            &["VI+", "VI-"],
            &[("period", 14)],
        ),
        entry("ATR", "ATR", &["main"], &[("period", 14)]),
    ];
    for item in items(&d["formulas"]) {
        let lines = items(&item["outputs"])
            .iter()
            .filter(|pair| !pair[1].is_null())
            .map(|pair| string(&pair[0]))
            .collect::<Vec<_>>();
        let mut row = entry(string(&item["name"]), string(&item["label"]), &lines, &[]);
        row["market"] = item["market"].clone();
        row["period"] = item["period"].clone();
        catalog.push(row);
    }
    let choices = |market: &str| {
        let allowed = |row: &&Value| string(&row["market"]).is_empty() || row["market"] == market;
        let names = catalog
            .iter()
            .filter(allowed)
            .map(|row| string(&row["name"]))
            .collect::<Vec<_>>();
        let mut presets = vec![
            ("reach", "刚变六红"),
            ("green3", "刚变三绿（恰好三个）"),
            ("green3plus", "刚达到至少三绿"),
            ("state", "现在是六红"),
            ("streak", "六红第 2–3 根"),
            ("return", "短暂三绿后恢复六红"),
        ];
        for name in [
            "YAOGU_BUY",
            "YAOGU_START",
            "YAOGU_TRACK",
            "CHIEF_RESONANCE",
            "HAOYUNLAI_WAVE",
        ] {
            if let Some(row) = catalog.iter().filter(allowed).find(|r| r["name"] == name) {
                let label = if name == "HAOYUNLAI_WAVE" {
                    "好运来 · 转强确认"
                } else {
                    string(&row["label"])
                        .split(" · ")
                        .next()
                        .unwrap_or_default()
                };
                presets.push((name, label));
            }
        }
        presets.push(("custom", "自定义条件 / 已保存方案"));
        json!({"names":names,"presets":presets})
    };
    let operators = [
        ("gt", "大于"),
        ("gte", "大于等于"),
        ("lt", "小于"),
        ("lte", "小于等于"),
        ("eq", "等于"),
        ("cross_above", "刚大于（上穿）"),
        ("cross_below", "刚小于（下穿）"),
        ("reach", "刚达到或超过"),
        ("fall", "刚降至或低于"),
        ("enter_eq", "刚等于（任一方向）"),
        ("rise_eq", "刚从下方升至等于"),
        ("fall_eq", "刚从上方降至等于"),
    ];
    json!({"catalog":catalog,"operators":operators,"periods":PERIODS,
      "CN":choices("CN"),"US":choices("US"),
      "defaults":{"left":"SIXPULSE","op":"reach","right":"NUMBER","value":6,"temporal":"current"},
      "limits":{"rules":12,"offset":250,"parameter":500,"window":250,"lookback":50},
      "timing":[
        ["current","该根满足（可持续）",false,null],
        ["streak","连续满足第几根",false,"连续至少几根"],
        ["all","窗口内每根满足",true,null],
        ["any","窗口内至少一根满足",true,null],
        ["count","窗口内满足次数",true,"至少几次"]
      ]
    })
}
