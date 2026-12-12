//! Trading desk view. Dynamic data is escaped text only. Buttons carry opaque
//! slots into the current render's enabled actions, never broker identifiers.
use super::{
    copy, eq, field, formatted, num, number, option_panel::is_option, terminal, text, yes,
};
use std::fmt::Write;

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn label(key: &str) -> String {
    escape(&formatted(key, 1))
}
fn money(key: &str) -> String {
    escape(&formatted(key, 2))
}
fn clock(key: &str) -> String {
    escape(&formatted(key, 3))
}
fn count(key: &str) -> usize {
    num(&format!("{key}.length")) as usize
}

const KINDS: [(&str, &str); 6] = [
    ("NORMAL", "限价"),
    ("MARKET", "市价"),
    ("STOP", "止损市价"),
    ("STOP_LIMIT", "止损限价"),
    ("TRAILING_STOP", "移动止损市价"),
    ("TRAILING_STOP_LIMIT", "移动止损限价"),
];
#[no_mangle]
pub extern "C" fn desk_order_names() {
    for (kind, name) in KINDS {
        text(kind, name);
    }
}
fn order_state(value: &str) -> &str {
    match value {
        "UNSUBMITTED" => "未提交",
        "WAITING_SUBMIT" => "等待提交",
        "SUBMITTING" => "提交中",
        "SUBMITTED" => "已提交",
        "FILLED_PART" => "部分成交",
        "FILLED_ALL" => "全部成交",
        "CANCELLED_ALL" => "已撤单",
        "CANCELLED_PART" => "部分撤单",
        "FAILED" => "失败",
        "DISABLED" => "未激活",
        "DELETED" => "已删除",
        "CANCELLING_ALL" | "CANCELLING_PART" => "撤单中",
        other => other,
    }
}
pub(super) fn operation_state(value: &str) -> &str {
    match value {
        "SENDING" => "发送中",
        "ACCEPTED" => "接口已受理",
        "REJECTED" => "已拒绝",
        "UNKNOWN" => "结果待核对",
        "RECONCILED" => "已核对",
        "MANUALLY_REVIEWED" => "人工已核对",
        other => other,
    }
}

enum Arg<'a> {
    None,
    Value(&'a str),
    Ratio(f64),
}
#[derive(Default)]
struct View {
    html: String,
    slots: usize,
}
impl View {
    fn action(&mut self, kind: &str, row: &str, arg: Arg<'_>) -> usize {
        let i = self.slots;
        self.slots += 1;
        text(&format!("kinds.{i}"), kind);
        if !row.is_empty() {
            copy(&format!("rows.{i}"), row);
        }
        let key = format!("args.{i}");
        match arg {
            Arg::None => (),
            Arg::Value(path) => copy(&key, path),
            Arg::Ratio(n) => number(&key, n),
        }
        i
    }

    fn button(&mut self, kind: &str, row: &str, arg: Arg<'_>, caption: &str, enabled: bool) {
        self.html.push_str("<button");
        if enabled {
            let slot = self.action(kind, row, arg);
            write!(self.html, r#" data-slot="{slot}""#).unwrap();
        } else {
            self.html.push_str(" disabled");
        }
        if kind == "template" {
            self.html
                .push_str(r#" title="以持仓成本计算；对可卖数量设置止损""#);
        }
        write!(self.html, ">{}</button>", escape(caption)).unwrap();
    }

    fn protections(&mut self) {
        let n = count("snapshot.protections");
        if n == 0 {
            return;
        }
        self.html
            .push_str(r#"<section class="trade-card"><h2>成交后止损跟进</h2>"#);
        for i in 0..n {
            let p = format!("snapshot.protections.{i}");
            let val = |key: &str| label(&format!("{p}.{key}"));
            let (class, state) = match field(&format!("{p}.state")).as_str() {
                "PAUSED" => (" trade-protection-paused", "需要处理"),
                "COMPLETE" => ("", "跟进结束"),
                _ => ("", "跟进中"),
            };
            write!(self.html,r#"<div class="trade-protection-row{class}"><strong>{} · {} · {state}</strong><p>{}</p><small>买单操作编号：{}</small>"#,val("code"),val("config.name"),val("message"),val("id")).unwrap();
            if !class.is_empty() {
                self.button(
                    "resume",
                    &p,
                    Arg::None,
                    "已核对，恢复跟进",
                    yes("realEnabled"),
                );
            }
            self.html.push_str("</div>");
        }
        self.html.push_str("</section>");
    }

    fn position(&mut self, p: &str) {
        let key = |name: &str| format!("{p}.{name}");
        let val = |name: &str| label(&key(name));
        let cost = if yes(&key("cost_price_valid")) {
            money(&key("cost_price"))
        } else {
            "—".into()
        };
        let profit = if yes(&key("pl_val_valid")) {
            money(&key("pl_val"))
        } else {
            "—".into()
        };
        let change = if num(&key("pl_val")) >= 0. {
            "trade-up"
        } else {
            "trade-down"
        };
        write!(self.html,r#"<tr><td><strong>{}</strong><small>{}</small></td><td>{} / {}</td><td>{cost}<small>{}</small></td><td class="{change}">{profit}</td><td><div class="trade-row-actions">"#,
            val("code"),val("stock_name"),val("qty"),val("can_sell_qty"),money(&key("nominal_price"))).unwrap();
        let available = num(&key("can_sell_qty")) >= 1.;
        for (ratio, caption) in [(0.25, "25%"), (0.5, "50%"), (1., "全部")] {
            self.button(
                "sell",
                p,
                Arg::Ratio(ratio),
                caption,
                available && yes("enabled"),
            );
        }
        self.html
            .push_str(r#"</div></td><td><div class="trade-row-actions">"#);
        let option = is_option(&field(&key("code")));
        if !option {
            let enabled = available && yes("realEnabled");
            for i in 0..count("prefs.stops") {
                let stop = format!("prefs.stops.{i}");
                self.button(
                    "stop",
                    p,
                    Arg::Value(&stop),
                    &format!("-{}%", field(&stop)),
                    enabled,
                );
            }
            for i in 0..count("prefs.templates") {
                let template = format!("prefs.templates.{i}");
                let name = formatted(&format!("{template}.name"), 1);
                self.button(
                    "template",
                    p,
                    Arg::Value(&template),
                    &format!("{name} · 持仓止损"),
                    enabled,
                );
            }
        }
        let hint = if option {
            "期权止损请在期权面板设置 · RTH / DAY"
        } else if eq("env", "REAL") {
            "股票 GTC · 常规时段；命名方案按成本，其余按现价"
        } else {
            "模拟环境不开放止损单"
        };
        write!(self.html, "</div><small>{hint}</small></td></tr>").unwrap();
    }

    fn order(&mut self, p: &str) {
        let key = |name: &str| format!("{p}.{name}");
        let val = |name: &str| label(&key(name));
        let (class, side) = if eq(&key("trd_side"), "BUY") {
            ("trade-up", "买入")
        } else {
            ("trade-down", "卖出")
        };
        let kind = formatted(&key("order_type"), 1);
        let title = escape(
            KINDS
                .iter()
                .find(|(k, _)| *k == kind)
                .map(|(_, v)| *v)
                .unwrap_or(&kind),
        );
        let price = if yes(&key("price")) {
            money(&key("price"))
        } else {
            "市价".into()
        };
        let trigger = if yes(&key("aux_price")) {
            format!("触发 {}", money(&key("aux_price")))
        } else if yes(&key("trail_value")) {
            format!("跟随 {}", val("trail_value"))
        } else {
            String::new()
        };
        let state = escape(order_state(&formatted(&key("order_status"), 1)));
        write!(self.html,r#"<tr><td><strong>{}</strong><small>{}</small></td><td class="{class}">{side}<small>{title}</small></td><td>{} / {}</td><td>{price}<small>{trigger}</small></td><td>{state}<small>{}</small></td><td><div class="trade-row-actions">"#,
            val("code"),val("order_id"),val("qty"),val("dealt_qty"),val("last_err_msg")).unwrap();
        let (cancel, modify) = terminal::order_actions(p);
        self.button("modify", p, Arg::None, "修改", modify);
        self.button("cancel", p, Arg::None, "撤单", cancel);
        self.html.push_str("</div></td></tr>");
    }

    fn entry(&mut self, p: &str) {
        let key = |name: &str| format!("{p}.{name}");
        let val = |name: &str| label(&key(name));
        let action = match field(&key("kind")).as_str() {
            "PLACE" => "下单",
            "MODIFY" => "改单",
            _ => "撤单",
        };
        let state = formatted(&key("state"), 1);
        let class = if state == "UNKNOWN" { "trade-down" } else { "" };
        write!(self.html,r#"<tr><td>{}<small>{}</small></td><td>{} · {action}<small>{} · {} 股</small></td><td class="{class}">{}<small>{}</small></td><td>"#,
            clock(&key("created")),val("id"),val("payload.code"),val("payload.side"),val("payload.qty"),escape(operation_state(&state)),val("result.message")).unwrap();
        let (pending, acknowledge) = terminal::journal_actions(p);
        if pending {
            self.html.push_str(r#"<div class="trade-row-actions">"#);
            self.button("reconcile", p, Arg::None, "核对券商", !yes("busy"));
            self.button("acknowledge", p, Arg::None, "人工核对", acknowledge);
            self.html.push_str("</div>");
        }
        self.html.push_str("</td></tr>");
    }

    fn render(&mut self) {
        self.protections();
        let tabs = [
            ("positions", "持仓", "snapshot.positions"),
            ("orders", "订单", "snapshot.orders"),
            ("journal", "操作流水", "journal"),
        ];
        let index = tabs
            .iter()
            .position(|(tab, _, _)| eq("tab", tab))
            .unwrap_or(0);
        let (tab, _, source) = tabs[index];
        self.html.push_str(r#"<section class="trade-card trade-ledger"><div class="trade-card-title"><div class="trade-tabs" role="tablist" aria-label="交易数据">"#);
        for (id, name, path) in tabs {
            let active = id == tab;
            let class = if active { "active" } else { "" };
            let slot = self.action(id, "", Arg::None);
            write!(self.html,r#"<button role="tab" aria-selected="{active}" class="{class}" data-slot="{slot}">{name}<span>{}</span></button>"#,count(path)).unwrap();
        }
        let stamp = if yes("snapshot.as_of") {
            format!("更新于 {}", clock("snapshot.as_of"))
        } else {
            "等待账户数据".into()
        };
        write!(self.html,r#"</div><small>{stamp}</small></div><div class="trade-table-wrap"><table class="market-table trade-{tab}"><thead><tr>"#).unwrap();
        let headers: &[&str] = match tab {
            "orders" => &[
                "股票 / 订单号",
                "方向 / 类型",
                "数量 / 已成交",
                "价格 / 触发",
                "券商状态",
                "操作",
            ],
            "journal" => &["时间 / 操作编号", "操作", "结果", "核对"],
            _ => &[
                "证券 / 合约",
                "持仓 / 可卖",
                "成本 / 现价",
                "浮动盈亏",
                "按现价限价卖出",
                "设置止损 · 按现价距离",
            ],
        };
        for header in headers {
            write!(self.html, "<th>{header}</th>").unwrap();
        }
        self.html.push_str("</tr></thead><tbody>");
        let n = count(source);
        for i in 0..n {
            let p = format!("{source}.{i}");
            match tab {
                "orders" => self.order(&p),
                "journal" => self.entry(&p),
                _ => self.position(&p),
            }
        }
        self.html.push_str("</tbody></table></div>");
        if n == 0 {
            let hint = if yes("account") {
                "暂无记录"
            } else {
                "选择账户后显示数据"
            };
            write!(self.html, r#"<div class="trade-empty">{hint}</div>"#).unwrap();
        }
        self.html.push_str(r#"</section><footer class="trade-footer">以券商持仓和订单记录为准 · 关闭网页不会撤销已受理订单</footer>"#);
    }
}

#[no_mangle]
pub extern "C" fn desk_ledger() {
    let mut view = View::default();
    view.render();
    text("html", &view.html);
}
