//! Defaults for an indicator-based trading plan and labels shared by its condition editors.
use serde_json::{json,Value};
use std::cell::RefCell;

fn defaults(source:&str,exit:bool)->Value {
    let (signal,threshold)=match source{
        "CHANLUN"=>if exit {("S2",1)} else {("B2",1)},
        "SIXPULSE"=>if exit {("greens",3)} else {("reds",6)},
        "MACD"=>if exit {("bearish",0)}else{("bullish",0)},
        "RSI"=>(if exit{"below"}else{"above"},50),
        _=>(if exit{"below"}else{"above"},0),
    };
    // Keep the V1 field order for serialized drafts and externally supplied numeric values.
    let params=match source {
        "SMA"|"EMA"=>json!([["period",20]]),
        "BOLL"=>json!([["period",20],["stddev",2]]),
        "BBI"=>json!([["periods",[3,6,12,24]]]),
        "VWAP"=>json!([["reset","session"]]),
        "RSI"=>json!([["period",14]]),
        "MACD"=>json!([["fast",12],["slow",26],["signal",9]]),
        _=>json!([]),
    };
    json!({"signal":signal,"threshold":threshold,"line":if source=="BOLL"{"mid"}else{"main"},
           "fields":params,"six":source=="SIXPULSE","average":matches!(source,"SMA"|"EMA")})
}

fn label(args:&Value)->String{
    let s=|key:&str| args[key].as_str().unwrap_or("undefined");
    let above=s("signal")=="above";
    let direction=if above{"≥"}else{"≤"};
    let name=s("source");
    let text=match name{
        "CHANLUN"=>match s("signal").strip_suffix("_LOCKED") {
            Some(_) => format!("缠论 {} 收盘锁定", crate::scanner_editor::chan_label(s("signal"))),
            None => format!("缠论 {} 候选",s("signal")),
        },
        "TREND"=>{
            let mut t=if above{"突破趋势线"}else{"跌破趋势线"}.to_owned();
            if args["anchors"]==true{t.push_str(&format!("（{} → {}）",s("price1"),s("price2")));}
            t
        }
        "SIXPULSE"=>format!("六脉至少 {} {}",s("threshold"),if s("signal")=="reds"{"红"}else{"绿"}),
        "MACD"=>format!("MACD {}",if s("signal")=="bullish"{"DIF ≥ DEA"}else{"DIF ≤ DEA"}),
        "RSI"=>format!("RSI{} {direction} {}",s("rsi"),s("threshold")),
        "PRICE"=>format!("价格 {direction} {}",s("threshold")),
        _=>{
            let band=if name=="BOLL"{match s("line"){"upper"=>"上轨","mid"=>"中轨","lower"=>"下轨","main"=>"",_=>"undefined"}}else{""};
            let average=if matches!(name,"SMA"|"EMA"){s("average")}else{""};
            format!("{} {}{average}{band}",if above{"站上"}else{"跌破"},s("label"))
        }
    };
    format!("{} · {text}",s("period"))
}

#[no_mangle]
pub extern "C" fn plan_anchors(size:usize,t1:f64,p1:f64,t2:f64,p2:f64)->bool{
    size==4 && [t1,p1,t2,p2].into_iter().all(|v|v.is_finite()&&v>0.0)
       && t1.fract()==0.0 && t2.fract()==0.0 && t1<t2 && t2<=8_640_000_000_000.0
}

thread_local!{static BUFFER:RefCell<(Vec<u8>,Vec<u8>)>=RefCell::default();}
#[no_mangle]
pub extern "C" fn plan_draft_input(len:usize)->*mut u8{
    BUFFER.with_borrow_mut(|(input,_)|{input.resize(len,0);input.as_mut_ptr()})
}
#[no_mangle]
pub extern "C" fn plan_draft_output()->*const u8{
    BUFFER.with_borrow_mut(|(input,output)|{
        let data:Value=serde_json::from_slice(input).unwrap_or_default();
        if data[0]=="details" {
            output.clear();
            output.extend_from_slice(include_str!("plan_draft.json").trim().as_bytes());
            return output.as_ptr();
        }
        let value=match data[0].as_str(){
            Some(action @ ("condition_controls"|"condition_change"|"condition_periods"|"trend_choices"))=>crate::plan_controls::dispatch(action,&data[1]),
            Some("history")=>crate::plan_history::dispatch(&data[1]),
            Some("price_text")=>Value::String(crate::plan_history::price(&data[1]["value"])),
            Some("formula")=>crate::plan_analysis::formula(&data[1]),
            Some("estimate_status")=>crate::plan_analysis::estimate_status(&data[1]),
            Some("pulse")=>crate::plan_analysis::pulse(&data[1]),
            Some("follow")=>crate::plan_analysis::follow(&data[1]),
            Some("references")=>crate::plan_analysis::references(&data[1]),
            Some("reference_prices")=>crate::plan_analysis::reference_prices(&data[1]),
            Some("defaults")=>defaults(data[1]["source"].as_str().unwrap_or(""),data[1]["exit"]==true),
            Some("label")=>Value::String(label(&data[1])),
            Some("import"|"symbol")=>crate::plan_import::dispatch(data[0].as_str().unwrap(),&data[1]),
            Some(action)=>crate::plan_autofill::dispatch(action,&data[1]),
            _=>Value::Null,
        };
        *output=serde_json::to_vec(&value).unwrap_or_default();output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn plan_draft_len()->usize{BUFFER.with_borrow(|(_,out)|out.len())}
