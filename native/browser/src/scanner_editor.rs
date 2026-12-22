//! Scanner editor metadata. Keep ordered arrays across the JSON boundary:
//! parameter order also appears in saved condition details.
use crate::{
    indicator_controls::PERIODS,
    scan_panel::{items, string},
};
use serde_json::{json, Value};

const DEFAULT_VALUE: u16 = 6;
pub(super) const CHAN_LINES: &[&str] = &[
    "B1", "B2", "B2S", "B3", "S1", "S2", "S2S", "S3",
    "B1_LOCKED", "B2_LOCKED", "B2S_LOCKED", "B3_LOCKED",
    "S1_LOCKED", "S2_LOCKED", "S2S_LOCKED", "S3_LOCKED",
    "DIV_TOP_LOCKED", "DIV_BOTTOM_LOCKED", "TREND_TOP_LOCKED", "TREND_BOTTOM_LOCKED",
    "RANGE_TOP_LOCKED", "RANGE_BOTTOM_LOCKED",
];
type Operand<'a> = (&'a str, &'a str, u16);
type Signal = (
    &'static str,
    &'static str,
    Operand<'static>,
    &'static str,
    Operand<'static>,
);

const fn operand<'a>(name: &'a str, line: &'a str) -> Operand<'a> {
    (name, line, DEFAULT_VALUE)
}

const fn number(value: u16) -> Operand<'static> {
    ("NUMBER", "", value)
}

// The order is visible in the watch dialog. Bind each operand's parameters
// from the same ordered catalog as the scanner, without duplicating them here.
#[rustfmt::skip]
const WATCH_GROUPS: &[(&str, &[Signal])] = &[
    ("MACD", &[
        ("金叉", "DIF 上穿 DEA", operand("MACD", "macd"), "cross_above", operand("MACD", "signal")),
        ("死叉", "DIF 下穿 DEA", operand("MACD", "macd"), "cross_below", operand("MACD", "signal")),
        ("顶背离", "价格高点抬高，DIF 高点降低", operand("MACD", "顶背离"), "eq", number(1)),
        ("底背离", "价格低点降低，DIF 低点抬高", operand("MACD", "底背离"), "eq", number(1)),
        ("底部钝化", "收盘价创新低，DIF 低点未同步降低", operand("MACD", "底部钝化"), "eq", number(1)),
        ("顶部钝化", "收盘价创新高，DIF 高点未同步抬高", operand("MACD", "顶部钝化"), "eq", number(1)),
        ("底部结构", "底部钝化后，DIF 转升确认", operand("MACD", "底部结构"), "eq", number(1)),
        ("顶部结构", "顶部钝化后，DIF 转降确认", operand("MACD", "顶部结构"), "eq", number(1)),
        ("底部钝化消失", "DIF 跌破参考低点", operand("MACD", "底部钝化消失"), "eq", number(1)),
        ("顶部钝化消失", "DIF 突破参考高点", operand("MACD", "顶部钝化消失"), "eq", number(1)),
    ]),
    ("KDJ", &[
        ("超卖", "K 值 ≤ 20", operand("KDJ", "k"), "lte", number(20)),
        ("超买", "K 值 ≥ 80", operand("KDJ", "k"), "gte", number(80)),
        ("金叉", "K 线上穿 D 线", operand("KDJ", "k"), "cross_above", operand("KDJ", "d")),
        ("死叉", "K 线下穿 D 线", operand("KDJ", "k"), "cross_below", operand("KDJ", "d")),
    ]),
    ("均线", &[
        ("上穿均线", "收盘价上穿 MA20", operand("PRICE", "close"), "cross_above", operand("SMA", "main")),
        ("下穿均线", "收盘价下穿 MA20", operand("PRICE", "close"), "cross_below", operand("SMA", "main")),
    ]),
    ("RSI", &[
        ("超卖", "RSI ≤ 30", operand("RSI", "main"), "lte", number(30)),
        ("超买", "RSI ≥ 70", operand("RSI", "main"), "gte", number(70)),
    ]),
    ("EMA", &[
        ("上穿 EMA20", "收盘价上穿 EMA20", operand("PRICE", "close"), "cross_above", operand("EMA", "main")),
        ("下穿 EMA20", "收盘价下穿 EMA20", operand("PRICE", "close"), "cross_below", operand("EMA", "main")),
    ]),
    ("布林带", &[
        ("突破上轨", "收盘价上穿上轨", operand("PRICE", "close"), "cross_above", operand("BOLL", "upper")),
        ("跌破下轨", "收盘价下穿下轨", operand("PRICE", "close"), "cross_below", operand("BOLL", "lower")),
    ]),
    ("肯特纳通道", &[
        ("突破上轨", "收盘价上穿上轨", operand("PRICE", "close"), "cross_above", operand("KC", "upper")),
        ("跌破下轨", "收盘价下穿下轨", operand("PRICE", "close"), "cross_below", operand("KC", "lower")),
    ]),
    ("成交量", &[
        ("突破均量", "成交量上穿 20 根均量", operand("VOLUME", "volume"), "cross_above", operand("VOLUME", "average")),
        ("跌破均量", "成交量下穿 20 根均量", operand("VOLUME", "volume"), "cross_below", operand("VOLUME", "average")),
    ]),
    ("DMI", &[
        ("金叉", "+DI 上穿 −DI", operand("DMI", "plus_di"), "cross_above", operand("DMI", "minus_di")),
        ("死叉", "+DI 下穿 −DI", operand("DMI", "plus_di"), "cross_below", operand("DMI", "minus_di")),
    ]),
    ("Vortex", &[
        ("金叉", "VI+ 上穿 VI−", operand("VORTEX", "VI+"), "cross_above", operand("VORTEX", "VI-")),
        ("死叉", "VI+ 下穿 VI−", operand("VORTEX", "VI+"), "cross_below", operand("VORTEX", "VI-")),
    ]),
    ("Aroon", &[
        ("金叉", "Aroon Up 上穿 Aroon Down", operand("AROON", "up"), "cross_above", operand("AROON", "down")),
        ("死叉", "Aroon Up 下穿 Aroon Down", operand("AROON", "up"), "cross_below", operand("AROON", "down")),
    ]),
    ("TRIX", &[
        ("金叉", "TRIX 上穿 信号线", operand("TRIX", "main"), "cross_above", operand("TRIX", "signal")),
        ("死叉", "TRIX 下穿 信号线", operand("TRIX", "main"), "cross_below", operand("TRIX", "signal")),
    ]),
    ("PPO", &[
        ("金叉", "PPO 上穿 信号线", operand("PPO", "main"), "cross_above", operand("PPO", "signal")),
        ("死叉", "PPO 下穿 信号线", operand("PPO", "main"), "cross_below", operand("PPO", "signal")),
    ]),
    ("MFI", &[
        ("超买", "MFI ≥ 80", operand("MFI", "main"), "gte", number(80)),
        ("超卖", "MFI ≤ 20", operand("MFI", "main"), "lte", number(20)),
    ]),
    ("AO", &[
        ("上穿零轴", "动量柱由负转正或由零转正", operand("AO", "hist"), "cross_above", number(0)),
        ("下穿零轴", "动量柱由正转负或由零转负", operand("AO", "hist"), "cross_below", number(0)),
    ]),
    ("缠论", &[
        ("一买 · B1", "最近反向笔已形成 · 一买候选有效", operand("CHANLUN", "B1"), "gte", number(1)),
        ("二买候选 · B2", "一买后首次回调守住低点，反向笔形成后，候选有效期间可连续满足", operand("CHANLUN", "B2"), "gte", number(1)),
        ("类二买 · B2S", "最近反向笔已形成 · 类二买候选有效", operand("CHANLUN", "B2S"), "gte", number(1)),
        ("三买 · B3", "最近反向笔已形成 · 三买候选有效", operand("CHANLUN", "B3"), "gte", number(1)),
        ("一卖 · S1", "最近反向笔已形成 · 一卖候选有效", operand("CHANLUN", "S1"), "gte", number(1)),
        ("二卖 · S2", "最近反向笔已形成 · 二卖候选有效", operand("CHANLUN", "S2"), "gte", number(1)),
        ("类二卖 · S2S", "最近反向笔已形成 · 类二卖候选有效", operand("CHANLUN", "S2S"), "gte", number(1)),
        ("三卖 · S3", "最近反向笔已形成 · 三卖候选有效", operand("CHANLUN", "S3"), "gte", number(1)),
        ("一买锁定 · B1_LOCKED", "收盘确认 · 仅在一买首次锁定时触发", operand("CHANLUN", "B1_LOCKED"), "gte", number(1)),
        ("二买锁定 · B2_LOCKED", "反向笔锁定二买，仅在首次确认的收盘 K 线上触发", operand("CHANLUN", "B2_LOCKED"), "gte", number(1)),
        ("类二买锁定 · B2S_LOCKED", "收盘确认 · 仅在类二买首次锁定时触发", operand("CHANLUN", "B2S_LOCKED"), "gte", number(1)),
        ("三买锁定 · B3_LOCKED", "收盘确认 · 仅在三买首次锁定时触发", operand("CHANLUN", "B3_LOCKED"), "gte", number(1)),
        ("一卖锁定 · S1_LOCKED", "收盘确认 · 仅在一卖首次锁定时触发", operand("CHANLUN", "S1_LOCKED"), "gte", number(1)),
        ("二卖锁定 · S2_LOCKED", "收盘确认 · 仅在二卖首次锁定时触发", operand("CHANLUN", "S2_LOCKED"), "gte", number(1)),
        ("类二卖锁定 · S2S_LOCKED", "收盘确认 · 仅在类二卖首次锁定时触发", operand("CHANLUN", "S2S_LOCKED"), "gte", number(1)),
        ("三卖锁定 · S3_LOCKED", "收盘确认 · 仅在三卖首次锁定时触发", operand("CHANLUN", "S3_LOCKED"), "gte", number(1)),
        ("顶背驰", "趋势或盘整 · 价格创新高，同向 MACD 柱面积缩小，仅在锁定时提醒", operand("CHANLUN", "DIV_TOP_LOCKED"), "gte", number(1)),
        ("底背驰", "趋势或盘整 · 价格创新低，同向 MACD 柱面积缩小，仅在锁定时提醒", operand("CHANLUN", "DIV_BOTTOM_LOCKED"), "gte", number(1)),
        ("趋势顶背驰", "趋势 · 价格创新高，同向 MACD 柱面积缩小，仅在锁定时提醒", operand("CHANLUN", "TREND_TOP_LOCKED"), "gte", number(1)),
        ("趋势底背驰", "趋势 · 价格创新低，同向 MACD 柱面积缩小，仅在锁定时提醒", operand("CHANLUN", "TREND_BOTTOM_LOCKED"), "gte", number(1)),
        ("盘整顶背驰", "盘整 · 价格创新高，同向 MACD 柱面积缩小，仅在锁定时提醒", operand("CHANLUN", "RANGE_TOP_LOCKED"), "gte", number(1)),
        ("盘整底背驰", "盘整 · 价格创新低，同向 MACD 柱面积缩小，仅在锁定时提醒", operand("CHANLUN", "RANGE_BOTTOM_LOCKED"), "gte", number(1)),
    ]),
    ("六脉", &[
        ("刚变六红", "红灯数达到 6", operand("SIXPULSE", "REDS"), "reach", number(6)),
        ("刚变六绿", "绿灯数达到 6", operand("SIXPULSE", "GREENS"), "reach", number(6)),
    ]),
];

pub(super) fn chan_label(code: &str) -> &str {
    match code.strip_suffix("_LOCKED").unwrap_or(code) {
        "B1" => "一买", "B2" => "二买", "B2S" => "类二买", "B3" => "三买",
        "S1" => "一卖", "S2" => "二卖", "S2S" => "类二卖", "S3" => "三卖",
        "DIV_TOP" => "顶背驰", "DIV_BOTTOM" => "底背驰",
        "TREND_TOP" => "趋势顶背驰", "TREND_BOTTOM" => "趋势底背驰",
        "RANGE_TOP" => "盘整顶背驰", "RANGE_BOTTOM" => "盘整底背驰",
        _ => code,
    }
}

fn entry(name: &str, label: &str, lines: &[&str], params: &[(&str, u16)]) -> Value {
    let default = operand(name, lines.first().copied().unwrap_or_default());
    json!({"name":name,"label":label,"lines":lines,"params":params,"line":default.1,"value":default.2})
}

fn basic_entry(name: &str, label: &str, lines: &[&str]) -> Value {
    let (_, params) = crate::indicator_schema::SCAN_PARAMETERS
        .iter()
        .find(|(key, _)| *key == name)
        .expect("basic scanner entry");
    entry(name, label, lines, params)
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
        entry("CHANLUN", "缠论 · 有效候选或收盘锁定事件为 1", CHAN_LINES, &[]),
        basic_entry("SMA", "MA 均线", &["main"]),
        basic_entry("EMA", "EMA 指数均线", &["main"]),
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
        basic_entry(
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
        ),
        basic_entry("RSI", "RSI", &["main"]),
        basic_entry("BOLL", "布林带", &["upper", "mid", "lower"]),
        basic_entry("VOLUME", "成交量", &["volume", "average"]),
        basic_entry("DMI", "DMI / ADX", &["plus_di", "minus_di", "adx"]),
        entry(
            "VORTEX",
            "Vortex · 涡旋指标",
            &["VI+", "VI-"],
            &[("period", 14)],
        ),
        basic_entry("ATR", "ATR", &["main"]),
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
    json!({"catalog":catalog,"watchGroups":WATCH_GROUPS,"operators":operators,"periods":PERIODS,
      "CN":choices("CN"),"US":choices("US"),
      "defaults":{"left":"SIXPULSE","op":"reach","right":"NUMBER","value":DEFAULT_VALUE,"temporal":"current"},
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
