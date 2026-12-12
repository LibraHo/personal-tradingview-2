//! Historical job records must describe the submitted plan, never the open editor.
use crate::{
    limit_board::escape,
    scan_history::{source, text, truth},
    scan_panel::{items, string},
    scan_rules::{label, line, period},
};
use serde_json::Value;
use std::{collections::HashSet, fmt::Write};

fn field(v: &Value) -> String {
    escape(&text(v))
}
fn fallback(v: &Value, default: &str) -> String {
    if v.is_null() {
        default.into()
    } else {
        field(v)
    }
}
fn list(v: &Value, default: &str) -> String {
    let joined = items(v).iter().map(field).collect::<Vec<_>>().join("、");
    if joined.is_empty() {
        default.into()
    } else {
        joined
    }
}
fn basis(k: &str) -> Option<&'static str> {
    match k {
        "qfq" => Some("前复权"),
        "none" => Some("不复权"),
        "hfq" => Some("后复权"),
        _ => None,
    }
}

fn sources(d: &Value) -> String {
    let mut rows = vec![];
    for pair in items(&d["sources"]) {
        let r = &pair[1];
        let live = if r["live_supported"] == false {
            format!(
                " · {}",
                if truth(&r["live_reason"]) {
                    field(&r["live_reason"])
                } else {
                    "推送不可用".into()
                }
            )
        } else if truth(&r["live"]) && r["live"] != r["history"] {
            format!(" · 推送 {}", field(&r["live"]))
        } else {
            String::new()
        };
        let adjustment = string(&r["adjustment"]);
        rows.push(format!(
            "{} {} · {}{live} · 日历 {}",
            if pair[0] == "US" { "美股" } else { "沪深" },
            field(&r["history"]),
            escape(basis(adjustment).unwrap_or(adjustment)),
            field(&r["calendar"])
        ));
    }
    if rows.is_empty() {
        let mut parts = string(&d["feed"]).split('/');
        let name = parts.next().unwrap_or_default();
        if let Some(key) = parts.next().and_then(basis) {
            return format!("{} · {key}", escape(name));
        }
        return "历史任务未记录口径".into();
    }
    rows.join("；")
}

fn scope(out: &mut String, d: &Value) {
    let target = &d["plan"]["scope"];
    let snapshot = &d["snapshot"];
    let name = match string(&target["kind"]) {
        "groups" => "指定分组",
        "favorites" => "关注板块",
        "symbols" => "指定代码",
        "members" => "指定板块成分",
        "" | "all" => "全部关注分组",
        _ => "",
    };
    let stamp = if snapshot.is_null() {
        "历史任务未保存分组快照".into()
    } else {
        format!("快照 {}", field(&d["stamp"]))
    };
    let _ = write!(
        out,
        r#"<div class="scan-audit-scope"><h5>当时的扫描范围</h5><p>{name} · {stamp}</p>"#
    );
    if snapshot["basis"] == "submission_watchlists" {
        let groups = items(&snapshot["selected_groups"]);
        let empty = items(&snapshot["empty_groups"]);
        let missing = &snapshot["missing_groups"];
        let names = groups
            .iter()
            .map(|g| {
                format!(
                    "{}（{} 个{}）",
                    field(&g["name"]),
                    field(&g["symbol_count"]),
                    if empty.contains(&g["id"]) {
                        "，空组"
                    } else {
                        ""
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("、");
        let excluded = items(&snapshot["excluded_groups"])
            .iter()
            .map(|g| field(&g["name"]))
            .collect::<Vec<_>>()
            .join("、");
        let blanks = groups
            .iter()
            .filter(|g| empty.contains(&g["id"]))
            .map(|g| field(&g["name"]))
            .collect::<Vec<_>>()
            .join("、");
        let _ = write!(
            out,
            "<p><strong>纳入分组：</strong>{}</p><p><strong>未纳入分组：</strong>{}</p>",
            if names.is_empty() {
                "无；按指定代码或板块扫描"
            } else {
                &names
            },
            if excluded.is_empty() {
                "无"
            } else {
                &excluded
            }
        );
        let warning = |flag| if flag { "scan-audit-warning" } else { "" };
        let _ = write!(
            out,
            r#"<p class="{}"><strong>找不到的指定分组：</strong>{}</p><p class="{}"><strong>空分组：</strong>{}</p>"#,
            warning(!items(missing).is_empty()),
            list(missing, "无"),
            warning(!empty.is_empty()),
            if blanks.is_empty() { "无" } else { &blanks }
        );
        if !groups.is_empty() {
            out.push_str("<details><summary>查看每组当时的代码名单</summary>");
            for g in groups {
                let _ = write!(
                    out,
                    "<p><strong>{} · {}</strong><br>{}</p>",
                    field(&g["name"]),
                    field(&g["id"]),
                    list(&g["symbols"], "空组")
                );
            }
            out.push_str("</details>");
        }
    } else {
        out.push_str("<p>历史任务没有保存可核验的纳入／排除分组快照，无法从当前分组反推。");
        let mut seen = HashSet::new();
        let names = items(&d["targetGroups"])
            .iter()
            .flat_map(items)
            .filter(|v| seen.insert(string(v)))
            .map(field)
            .collect::<Vec<_>>()
            .join("、");
        if !names.is_empty() {
            let _ = write!(out, "已执行标的记录的所属分组：{names}。");
        }
        if !items(&snapshot["target_groups"]).is_empty() {
            let _ = write!(
                out,
                "固定名单所属分组：{}。",
                list(&snapshot["target_groups"], "")
            );
        }
        out.push_str("</p>");
    }
    for (key, label) in [("groups", "指定分组编号"), ("symbols", "指定代码")] {
        if !items(&target[key]).is_empty() {
            let _ = write!(out, "<p>{label}：{}</p>", list(&target[key], ""));
        }
    }
    out.push_str("</div>");
}

fn operand(out: &mut String, o: &Value, d: &Value) {
    let fixed = o["name"] == "NUMBER";
    let title = if fixed {
        format!("固定数值 {}", field(&o["value"]))
    } else {
        escape(label(o, &d["labels"]))
    };
    let _ = write!(
        out,
        r#"<div class="scan-audit-operand"><strong>{title}</strong><span>{}"#,
        field(&o["name"])
    );
    if !fixed {
        let code = string(&o["line"]);
        let _ = write!(
            out,
            " · 输出 {}（{}）",
            escape(if code == "average" {
                "均量"
            } else {
                line(code)
            }),
            escape(code)
        );
    }
    let _ = write!(
        out,
        " · 取值偏移 {} 根 · 倍数 {}</span>",
        fallback(&o["offset"], "0"),
        fallback(&o["scale"], "1")
    );
    let revision = string(&o["formula_revision"]);
    if !items(&o["params"]).is_empty() {
        out.push_str(r#"<div class="scan-audit-params">"#);
        for pair in items(&o["params"]) {
            let _ = write!(
                out,
                "<span>{} = {}</span>",
                field(&pair[0]),
                field(&pair[1])
            );
        }
        out.push_str("</div>");
    } else {
        let desc = if fixed || o["name"] == "PRICE" {
            "无指标周期参数"
        } else if !revision.is_empty() {
            "使用固定公式参数"
        } else if truth(&d["recorded"]) {
            "无可调参数"
        } else {
            "旧任务未保存展开的默认参数"
        };
        let _ = write!(out, "<span>{desc}</span>");
    }
    if !revision.is_empty() {
        let _ = write!(
            out,
            "<small>公式版本 {}</small>",
            escape(&revision.chars().take(12).collect::<String>())
        );
    }
    out.push_str("</div>");
}

pub(super) fn render(d: &Value) -> String {
    let plan = &d["plan"];
    let mut out = String::from(
        r#"<header><div><h4>本次扫描完整记录</h4><p>保存本次任务使用的条件与范围，修改上方编辑器不会改写这里。</p></div><button data-action="export">导出本次记录</button></header><dl class="scan-audit-overview">"#,
    );
    let monitor = if truth(&d["monitorName"]) {
        format!(" · {}", field(&d["monitorName"]))
    } else {
        String::new()
    };
    let periods = items(&plan["periods"])
        .iter()
        .map(|p| escape(&period(string(p))))
        .collect::<Vec<_>>()
        .join("、");
    for (heading, value) in [
        ("触发来源", format!("{}{monitor}", source(d))),
        (
            "方案",
            format!(
                "{} · v{}",
                if truth(&plan["name"]) {
                    field(&plan["name"])
                } else {
                    "未命名".into()
                },
                fallback(&plan["version"], "1")
            ),
        ),
        ("决策周期", periods),
        (
            "条件组合",
            format!(
                "{} · 最近 {} 根寻找命中",
                if plan["join"] == "any" {
                    "任意一条满足（OR）"
                } else {
                    "全部条件满足（AND）"
                },
                fallback(&plan["lookback"], "1")
            ),
        ),
        (
            "行情口径",
            format!(
                "{} · 常规时段 · {}",
                if truth(&plan["live"]) {
                    "包含当前未收线 K 线"
                } else {
                    "仅已收线 K 线"
                },
                sources(d)
            ),
        ),
    ] {
        let _ = write!(out, "<div><dt>{heading}</dt><dd>{value}</dd></div>");
    }
    out.push_str("</dl>");
    scope(&mut out, d);
    let rules = items(&plan["rules"]);
    let _ = write!(out, "<h5>全部条件与指标参数 · {} 条</h5>", rules.len());
    for (i, r) in rules.iter().enumerate() {
        let title = if truth(&r["name"]) {
            format!(" · {}", field(&r["name"]))
        } else {
            String::new()
        };
        let p = if truth(&r["period"]) {
            escape(&period(string(&r["period"])))
        } else {
            "跟随决策周期".into()
        };
        let op = string(&r["op"]);
        let _ = write!(
            out,
            r#"<article class="scan-audit-rule"><h5>条件 {}{title}</h5><p><strong>{}</strong> · {p} · 条件在 {} 根前结束</p><div class="scan-audit-operands">"#,
            i + 1,
            escape(d["operators"][op].as_str().unwrap_or(op)),
            fallback(&r["offset"], "0")
        );
        for (key, label) in [("left", "左侧指标／数值"), ("right", "右侧指标／比较值")]
        {
            let _ = write!(out, "<div><small>{label}</small>");
            operand(&mut out, &r[key], d);
            out.push_str("</div>");
        }
        let mode = string(&r["temporal"]);
        let label = match mode {
            "streak" => "连续满足",
            "all" => "窗口内每根满足",
            "any" => "窗口内至少一次",
            "count" => "窗口内满足次数",
            _ => "该根满足（可持续）",
        };
        let _ = write!(out, "</div><p>满足方式：{label}");
        if matches!(mode, "all" | "any" | "count") {
            let _ = write!(out, " · 窗口 {} 根", fallback(&r["window"], "1"));
        }
        if matches!(mode, "streak" | "count") {
            let _ = write!(
                out,
                " · 下限 {}，上限 {}",
                fallback(&r["min_count"], "1"),
                fallback(&r["max_count"], "不限")
            );
        }
        out.push_str("</p></article>");
    }
    out
}
