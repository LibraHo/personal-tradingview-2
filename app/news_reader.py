"""Read-only adapter for the moomoo Python SDK in the existing market container."""
import contextlib
import datetime as dt
import json
import os
import re
import signal
import sqlite3
import sys
import urllib.request
from zoneinfo import ZoneInfo

import moomoo as mm

SHANGHAI = ZoneInfo("Asia/Shanghai")
output = sys.stdout


def emit(kind, payload):
    row = {"kind": kind, "at": dt.datetime.now(SHANGHAI).isoformat(timespec="seconds"), **payload}
    print(json.dumps(row, ensure_ascii=False, allow_nan=False, separators=(",", ":")), file=output, flush=True)


def read_market(path):
    with urllib.request.urlopen("http://127.0.0.1:8000/api/" + path, timeout=12) as response:
        return json.load(response)


def frame(query, columns):
    code, rows = query[:2]
    if code != mm.RET_OK:
        raise RuntimeError(str(rows)[:160])
    return json.loads(rows[columns.split()].to_json(orient="records", force_ascii=False)) if len(rows) else []


def workspace():
    market = read_market("settings/workspace")["value"]["markets"]["CN"]
    groups = [{"name": g["name"], "symbols": g["symbols"]} for g in market["groups"]]
    symbols = list(dict.fromkeys(s for g in groups for s in g["symbols"] if re.fullmatch(r"(?:SZ|SH)\.[0-9]{6}", s)))
    names = {}
    for pos in range(0, len(symbols), 50):
        result = read_market("symbols/names?prefer_cache=true&symbols=" + ",".join(symbols[pos:pos+50]))
        names.update(result["names"])
    return groups, names


def quotes(context, names):
    fields = "code name update_time last_price prev_close_price open_price high_price low_price volume turnover"
    rows = frame(context.get_market_snapshot(list(names)), fields)
    emit("quotes", {"rows":rows})


def desk_plans(match=None):
    """Read the same plan pages as PlanTracking. Discard fills and account fields."""
    offset = 0
    items = {}
    while True:
        page = read_market(f"review/ledger/book?market=CN&limit=100&offset={offset}")
        for p in page["plans"]:
            if match and p.get("status")=="active" and all(p.get(s)==match.get(s) for s in ("symbol","updated_at","period","side")):
                return p
            if p["status"] in ("active","draft"):
                items[p["id"]] = {k:p[k] for k in ("symbol","status","period","side","updated_at")}
        next_offset = page.get("next_offset")
        if len(page["plans"]) < 100 or next_offset is None:
            return None if match else list(items.values())
        if next_offset <= offset:
            raise RuntimeError("invalid plan pagination")
        offset = next_offset


def daily(names):
    series={}
    with contextlib.closing(sqlite3.connect("file:"+os.environ["DB_PATH"]+"?mode=ro",uri=True,timeout=2)) as db:
        for code in dict.fromkeys(["SH.000001",*names]):
            bars=db.execute("""
                SELECT date(time,'unixepoch','+8 hours'),open,high,low,close,volume
                FROM bars WHERE period='1d' AND mode='regular' AND symbol=?
                AND scope=(SELECT max(scope) FROM bars WHERE symbol=? AND period='1d'
                           AND mode='regular' AND scope LIKE 'opend/qfq/%')
                ORDER BY time DESC LIMIT 120
            """,(code,code)).fetchall()
            if bars:
                series[code]=bars[::-1]
    return series


def news(context, symbol, keyword, kind):
    fields = "title news_sub_type source publish_time view_count related_securities url"
    response = context.get_search_news(keyword, max_count=60, news_sub_type=kind)
    emit("news", {"symbol":symbol, "query":keyword, "type":kind, "rows":frame(response,fields)})


def analyze(item):
    """Use the deployed read-only Market completion ABI. No credentials leave the container."""
    from app.agent_settings import active_config
    from app.agent_client import complete
    from contextlib import closing
    single = item["plan"].get("scope") == "news"
    plan = {} if single else desk_plans(item["plan"])
    if not single and not plan:
        emit("error",{"message":"stale_plan"})
        return
    with closing(sqlite3.connect("file:"+os.environ["DB_PATH"]+"?mode=ro",uri=True,timeout=3)) as db:
        provider,url,token,agent=active_config(db)
    if provider!="openclaw" or agent!="invest":
        emit("error",{"message":"channel_changed"})
        return
    def clean(value):
        s=str(value or "")[:1800]
        s=re.sub(r"(?:账号|账户|资金|仓位|持仓数量|买入数量|卖出数量|持仓成本)[^。；;\n]{0,45}","[已省略]",s)
        s=re.sub(r"(?<!\d)\d{7,}(?!\d)|\d[\d,.]*\s*(?:股|手|万元|万股)","[已省略]",s)
        return s
    details=plan.get("details") or {}
    logic={"trigger":clean(plan.get("trigger"))}
    for key in ("entry","exit"):
        group=details.get(key) or {}
        if group.get("items"):
            logic[key]={"join":group.get("join"),"items":[{k:c[k] for k in ("source","period","signal","threshold","line","confirmation") if k in c} for c in group["items"][:12]]}
        if details.get(key+"_note"):
            logic[key+"_note"]=clean(details[key+"_note"])
    if not single and not logic.get("trigger") and len(logic)==1:
        emit("error",{"message":"no_logic"})
        return
    inputs={"evidence":item["events"]}
    if not single:
        inputs.update(plan=item["plan"],logic=logic)
    answer=complete(url,token,agent,item["prompt"],inputs,"openclaw")
    # Only relay the structured response. Never expose the original trigger or settings.
    text=answer.strip()
    if text.startswith(chr(96)*3):
        text=text.split("\n",1)[-1].rsplit(chr(96)*3,1)[0].strip()
    try:
        parsed=json.loads(text)
        if not isinstance(parsed,dict) or not isinstance(parsed.get("items"),list):
            raise ValueError("invalid")
    except (ValueError,TypeError):
        emit("error",{"message":"invalid_model_output"})
        return
    emit("analysis",{"provider":"OpenClaw","agent":"invest","items":parsed["items"],"logic_fields":list(logic)})


def serve():
    """Keep one read-only SDK session for the lifetime of this input stream."""
    context = None
    try:
        while True:
            signal.alarm(360)
            raw = sys.stdin.buffer.readline(131072)
            if not raw:
                break
            signal.alarm(24)
            try:
                item = json.loads(raw)
                kind = item["type"]
                if kind == "ANALYZE":
                    signal.alarm(140)
                    analyze(item)
                    continue
                if kind == "META":
                    groups, names = workspace()
                    plans = desk_plans()
                    more = sorted({p["symbol"] for p in plans if re.fullmatch(r"(?:SZ|SH)\.[0-9]{6}",p["symbol"]) and p["symbol"] not in names})
                    for i in range(0,len(more),50):
                        names.update(read_market("symbols/names?prefer_cache=true&symbols="+",".join(more[i:i+50]))["names"])
                    try:
                        hits = read_market("scanner/events?limit=30&before=0&after=0&market=CN")["items"]
                        hits = [{k:h[k] for k in ("symbol","cursor","detected_at","period")} for h in hits if h.get("confirmed")]
                    except Exception:
                        hits = None
                    emit("meta", {"groups":groups, "names":names, "plans":plans, "hits":hits,"daily":daily(names)})
                    continue
                if context is None:
                    context = mm.OpenQuoteContext(host=os.environ["OPEND_HOST"],port=int(os.getenv("OPEND_PORT","11111")))
                if kind == "CALENDAR":
                    start = dt.date.fromisoformat(item["start"])
                    end = start + dt.timedelta(days=6)
                    fields = "security name earnings_date pub_type period_text eps_actual eps_predict revenue_actual revenue_predict"
                    rows = frame(context.get_earnings_calendar(mm.Market.SH,begin_date=str(start),end_date=str(end)),fields)
                    emit("calendar",{"begin":str(start),"end":str(end),"rows":[r for r in rows if r["security"] in item["symbols"]]})
                elif kind in ("ALL","NEWS","NOTICE","RATING"):
                    news(context,item["symbol"],item["name"],kind)
                elif kind == "QUOTE":
                    quotes(context,[item["symbol"]])
                elif kind == "SNAPSHOT":
                    quotes(context,item["symbols"])
                else:
                    raise ValueError("unknown operation")
            except Exception as exc:
                reason = str(exc).lower()
                limited = any(s in reason for s in ("频繁","频率","限频","頻率","too many","too frequent","rate limit"))
                emit("error",{"message":"rate_limit" if limited else "sdk_failure"})
    finally:
        if context is not None:
            context.close()


if __name__=="__main__":
    with contextlib.redirect_stdout(sys.stderr):
        rsa_file = os.environ.get("OPEND_RSA_FILE")
        if rsa_file:
            mm.SysConfig.enable_proto_encrypt(True)
            mm.SysConfig.set_init_rsa_file(rsa_file)
        serve()
