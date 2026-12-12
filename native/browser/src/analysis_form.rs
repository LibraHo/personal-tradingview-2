//! Reference-period and indicator selection for a mounted chart analysis dialog.
use crate::limit_board::escape;
use serde::Deserialize;
use std::{cell::RefCell, fmt::Write};

#[derive(Default, Deserialize)]
struct Options {
    periods: Vec<(String, String)>,
    indicators: Vec<(String, String)>,
    defaults: Vec<String>,
}
#[derive(Default)]
struct Form {
    options: Options,
    periods: Vec<String>,
    indicators: Vec<String>,
    input: Vec<u8>,
    output: String,
}
thread_local! {static FORM:RefCell<Form>=RefCell::default();}
#[no_mangle]
pub extern "C" fn analysis_form_input(len: usize) -> *mut u8 {
    FORM.with_borrow_mut(|f| {
        f.input.resize(len, 0);
        f.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn analysis_form_config() -> bool {
    FORM.with_borrow_mut(|f| {
        let Ok(options) = serde_json::from_slice::<Options>(&f.input) else {
            return false;
        };
        f.periods = options.defaults.clone();
        f.options = options;
        true
    })
}
#[no_mangle]
pub extern "C" fn analysis_form_toggle(indicator: bool, index: usize, checked: bool) {
    FORM.with_borrow_mut(|f| {
        let (choices, selection) = if indicator {
            (&f.options.indicators, &mut f.indicators)
        } else {
            (&f.options.periods, &mut f.periods)
        };
        let Some((key, _)) = choices.get(index) else {
            return;
        };
        if checked {
            if !selection.contains(key) && (indicator || selection.len() < 3) {
                selection.push(key.clone());
            }
        } else {
            selection.retain(|k| k != key);
        }
    })
}
#[no_mangle]
pub extern "C" fn analysis_form_flag(indicator: bool, index: usize) -> u8 {
    FORM.with_borrow(|f| {
        let (choices, selection) = if indicator {
            (&f.options.indicators, &f.indicators)
        } else {
            (&f.options.periods, &f.periods)
        };
        let checked = choices
            .get(index)
            .is_some_and(|(key, _)| selection.contains(key));
        u8::from(checked) | (u8::from(!indicator && !checked && selection.len() >= 3) << 1)
    })
}
#[no_mangle]
pub extern "C" fn analysis_form_selection() -> *const u8 {
    FORM.with_borrow_mut(|f| {
        f.output = serde_json::to_string(&(&f.periods, &f.indicators)).expect("string selections");
        f.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn analysis_form_text() -> *const u8 {
    FORM.with_borrow_mut(|f| {
        f.output = "分析顶底形态、旗形和趋势线。主周期最多 80 根".into();
        if !f.periods.is_empty() {
            f.output.push_str("，每个参考周期最多 40 根");
        }
        f.output.push('。');
        f.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn analysis_form_choices() -> *const u8 {
    FORM.with_borrow_mut(|f|{
        let mut html=String::new();
        for (indicator,choices,title) in [(false,&f.options.periods,"参考周期 <small>最多 3 个</small>"),(true,&f.options.indicators,"参考指标")] {
            if !indicator && choices.is_empty(){continue;}
            let _=write!(html,r#"<fieldset class="analysis-choices"><legend>{title}</legend>"#);
            for (index,(_,label)) in choices.iter().enumerate(){
                let _=write!(html,r#"<label><input type="checkbox" data-index="{index}" data-indicator="{}">{}</label>"#,u8::from(indicator),escape(label));
            }
            html.push_str("</fieldset>");
        }
        f.output=html;f.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn analysis_form_len() -> usize {
    FORM.with_borrow(|f| f.output.len())
}

#[derive(Deserialize)]
struct Coverage {
    period: String,
    mode: String,
    count: u64,
    last: Option<String>,
    stale: bool,
    issue: Option<String>,
}
#[derive(Deserialize)]
struct Report {
    analysis: String,
    started: String,
    completed: String,
    indicators: Vec<String>,
    coverage: Vec<Coverage>,
    us: bool,
}
#[no_mangle]
pub extern "C" fn analysis_form_report() -> *const u8 {
    FORM.with_borrow_mut(|f|{
        let Ok(report)=serde_json::from_slice::<Report>(&f.input) else {f.output.clear();return f.output.as_ptr();};
        let mut html=format!(r#"<h3>盘面解读</h3><p class="report-time">开始 {} · 完成 {}</p>"#,escape(&report.started),escape(&report.completed));
        if !report.indicators.is_empty(){
            let names:Vec<_>=report.indicators.iter().map(|key|{
                let label=f.options.indicators.iter().find(|(k,v)|k==key && !v.is_empty()).map(|(_,v)|v).unwrap_or(key);
                escape(label)
            }).collect();
            let _=write!(html,"<p>参考指标 · {}</p>",names.join("、"));
        }
        let _=write!(html,r#"<div class="analysis-text">{}</div><details class="analysis-samples"><summary>行情样本 <small>{}</small></summary><ul>"#,escape(&report.analysis),if report.us{"美东时间"}else{"北京时间"});
        for row in report.coverage{
            let mode=match row.mode.as_str(){"regular"=>"常规时段","extended"=>"盘前、常规及盘后","all"=>"全时段",_=>""};
            let _=write!(html,"<li><strong>{}</strong> · {mode} · {} 根",escape(&row.period),row.count);
            if let Some(stamp)=row.last{let _=write!(html," · {}",escape(&stamp));}
            html.push(' ');
            if row.stale{html.push_str("<b>缓存未同步</b>");}
            html.push(' ');
            if let Some(issue)=row.issue {html.push_str(&escape(&issue));}
            html.push_str("</li>");
        }
        html.push_str("</ul></details>");
        f.output=html; f.output.as_ptr()
    })
}
