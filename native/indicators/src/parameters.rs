//! Shared parameter fields for the chart editor and scanner. KDJ adhesion
//! is a chart overlay and does not change the scalar K, D or J series.
use serde_json::{json, Value};

// Shared by the production browser editor, scan engine and job audit.
// Missing legacy chart periods fall back to 14 even for indicators whose
// new editor entries explicitly choose 20.
pub const LEGACY_PERIOD: u16 = 14;
pub const FACTOR: u16 = 2;
pub const BBI: [u16; 4] = [3, 6, 12, 24];
pub const MACD: [u16; 3] = [12, 26, 9];
pub const MACD_FIELDS: &[(&str, u16)] =
    &[("fast", MACD[0]), ("slow", MACD[1]), ("signal", MACD[2])];

pub const SCAN_PARAMETERS: &[(&str, &[(&str, u16)])] = &[
    ("SMA", &[("period", 20)]),
    ("EMA", &[("period", 20)]),
    ("RSI", &[("period", 14)]),
    ("BOLL", &[("period", 20), ("stddev", FACTOR)]),
    ("VOLUME", &[("period", 20)]),
    ("DMI", &[("period", 14)]),
    ("ATR", &[("period", 14)]),
    ("MACD", MACD_FIELDS),
];

// Field order is the V1 form, exported JSON and validation order. The same
// schema drives both the editor and computations loaded from a workspace.
pub fn advanced_schema() -> Value {
    let integer =
        |key: &str, label: &str, value: u16| json!({"key":key,"label":label,"value":value});
    let period = |n| integer("period", "计算周期", n);
    let signal = |n| integer("signal", "信号周期", n);
    let factor = |key: &str, label: &str, value: f64, max: u16| json!({"key":key,"label":label,"value":value,"step":0.01,"max":max});
    let atr = |n| factor("multiplier", "ATR 倍数", n, 100);
    let pair = |fast, slow| {
        vec![
            integer("fast", "快线周期", fast),
            integer("slow", "慢线周期", slow),
        ]
    };
    let mut ppo = pair(12, 26);
    ppo.push(signal(9));
    let mut kdj = vec![
        period(9),
        integer("smoothK", "K 平滑周期", 3),
        integer("smoothD", "D 平滑周期", 3),
    ];
    let candle = kdj.clone();
    kdj.push(json!({"key":"adhesionSpread","label":"粘合最大间距","value":6,"step":0.1,"max":100}));
    kdj.push(integer("adhesionBars", "粘合连续根数", 3));
    let boll = [period(20), factor("stddev", "标准差倍数", 2., 100)];
    let six = [
        ("fast", "MACD 快线", 8),
        ("slow", "MACD 慢线", 13),
        ("signal", "MACD 信号", 5),
        ("kdjPeriod", "KDJ 窗口", 8),
        ("smoothK", "K 平滑", 3),
        ("smoothD", "D 平滑", 3),
        ("rsiFast", "RSI 快线", 5),
        ("rsiSlow", "RSI 慢线", 13),
        ("lwrPeriod", "LWR 窗口", 13),
        ("lwrSmooth1", "LWR 一次平滑", 3),
        ("lwrSmooth2", "LWR 二次平滑", 3),
        ("bbi1", "BBI 周期 1", 3),
        ("bbi2", "BBI 周期 2", 6),
        ("bbi3", "BBI 周期 3", 12),
        ("bbi4", "BBI 周期 4", 24),
        ("mtmFast", "MTM 快线", 5),
        ("mtmFastSmooth", "MTM 快线二次平滑", 3),
        ("mtmSlow", "MTM 慢线", 13),
        ("mtmSlowSmooth", "MTM 慢线二次平滑", 8),
    ]
    .map(|(key, label, n)| integer(key, label, n));
    json!({
        "MSIGM8":[integer("fast","MACD 快线",12),integer("slow","MACD 慢线",26),integer("signal","MACD 信号",9),
            integer("validBars","有效 K 线数",8),{"key":"bufferRate","label":"突破缓冲比例","value":0.0003,"step":0.0001,"min":0,"max":1}],
        "SIXPULSE":six,"SIXPULSE_SIGNAL":six,"KDJ":kdj,"KDJ_CANDLE":candle,"MFI":[period(14)],
        "KC":[period(20),integer("atrPeriod","ATR 周期",10),atr(2.)],"SUPERTREND":[period(10),atr(3.)],
        "SAR":[factor("start","初始加速",0.02,1),factor("increment","加速步长",0.02,1),factor("maximum","最大加速",0.2,1)],
        "STOCHRSI":[integer("rsiPeriod","RSI 周期",14),integer("period","随机窗口",14),
            integer("smoothK","K 平滑周期",3),integer("smoothD","D 平滑周期",3)],
        "HMA":[period(21)],"EXPMA":pair(12,50),"DEMA":[period(20)],"TEMA":[period(20)],
        "TRIX":[period(15),signal(9)],"PPO":ppo,"AO":pair(5,34),"BIAS":[period(6)],
        "CHO":pair(3,10),"BBW":boll,"BBP":boll,"AROON":[period(25)]
    })
}
