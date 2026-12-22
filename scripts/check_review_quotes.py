"""Exercise one US and one mainland symbol through the trial listener only."""
import json
import os
import time
from urllib import parse, request, error

from websockets.sync.client import connect


def read(endpoint, **args):
    url = "http://127.0.0.1:8000/api/" + endpoint + "?" + parse.urlencode(args)
    try:
        with request.urlopen(url, timeout=45) as response:
            result = json.load(response)
    except error.HTTPError as exc:
        detail = exc.read().decode(errors="replace")
        markers = [s for s in ("权限", "额度", "频率", "不支持", "未开通", "无数据",
                               "休市", "超时", "permission", "quota") if s in detail]
        print(endpoint, exc.code, markers, flush=True)
        return {}
    except (TimeoutError, OSError, ValueError) as exc:
        print(endpoint, type(exc).__name__, flush=True)
        return {}
    if isinstance(result, dict):
        summary = {k:len(v) for k,v in result.items() if isinstance(v,list) and k.isidentifier()}
    else:
        summary = len(result)
    print(endpoint, "200", summary, flush=True)
    return result


def main():
    if os.environ.get("NAS_MARKET_QUOTE_TRIAL") != "1" or os.environ.get("BROKER_PROVIDER") != "disabled":
        raise SystemExit("Requires the isolated quote trial")
    if os.environ.get("OPEND_HOST") != "review-quote-link":
        raise SystemExit("Requires the isolated relay")
    read("quotes", symbols="US.AAPL,SH.600000")
    read("symbols/names", symbols="US.AAPL,SH.600000", prefer_cache="true")
    for market, symbol, mode in (("US", "US.AAPL", "all"), ("CN", "SH.600000", "regular")):
        print(market, flush=True)
        params = dict(symbol=symbol, period="5m", mode=mode)
        data = read("bars", **params, days=4, limit=1200)
        bars = data.get("bars", [])
        if bars:
            assert all(a["time"] < b["time"] for a,b in zip(bars,bars[1:]))
            assert all({"time","open","high","low","close","volume"} <= bar.keys() for bar in bars)
            print("sessions", sorted({b.get("session","") for b in bars}), "stale", data.get("stale"), flush=True)
            read("indicators", **params, days=4, name="MACD")
        uri = "ws://127.0.0.1:8000/api/stream?" + parse.urlencode(params)
        try:
            with connect(uri, open_timeout=15, proxy=None) as ws:
                first = json.loads(ws.recv(timeout=20))
                print("stream", first["type"], first.get("connected"), flush=True)
        except Exception as exc:
            print("stream", type(exc).__name__, flush=True)
        time.sleep(1)
        read("capital-flow", symbol=symbol, cycle="day")
        time.sleep(1)
        read("radar/catalog", market=market, kind="industry")
        if market == "US":
            for endpoint in ("depth", "order-flow", "classified-vwap", "option-profile"):
                time.sleep(2)
                read(endpoint, symbol=symbol)
        else:
            read("chips/summary", market=market, offset=0, limit=5)


if __name__ == "__main__":
    main()
