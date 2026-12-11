"""Local symbol search with periodically refreshed OpenD directories."""
import asyncio
import heapq
import logging
import re
import time
from concurrent.futures import ThreadPoolExecutor

try:
    from nasmarket_scan_native import SymbolDirectory
except ImportError:
    SymbolDirectory = None

LOG = logging.getLogger(__name__)
MAX_AGE = 86400
CHECK_INTERVAL = 300
A_SHARE = re.compile(r'(?:SH\.6\d{5}|SZ\.[03]\d{5})')
US_SYMBOL = re.compile(r'US\.[A-Z0-9.]{1,12}')
DIRECTORIES = {
    'symbol_directory.' + exchange + suffix: (exchange, stock_type, kind)
    for exchange in ('SH', 'SZ', 'US')
    for stock_type, kind, suffix in (('STOCK', 'stock', ''), ('ETF', 'etf', '.ETF'), ('IDX', 'index', '.IDX'))
    if exchange != 'US' or kind != 'index'
}


def fresh_directories(db):
    return {row[0] for row in db.execute(
        "SELECT key FROM settings WHERE key GLOB 'symbol_directory.*' AND CAST(value AS REAL)>?",
        (time.time() - MAX_AGE,))}


def refresh_directory(bridge, connect_db, key):
    from moomoo import RET_OK
    exchange, stock_type, kind = DIRECTORIES[key]
    with bridge.lock:
        bridge.rate_limit()
        status, frame = bridge.ensure().get_stock_basicinfo(market=exchange, stock_type=stock_type)
        bridge.last_activity = time.monotonic()
    if status != RET_OK:
        raise RuntimeError('证券目录请求失败')
    now = time.time()
    rows = []
    pattern = US_SYMBOL if exchange == 'US' else (
        A_SHARE if kind == 'stock' else re.compile(r'(?:SH|SZ)\.\d{6}'))
    for entry in frame.to_dict('records'):
        code = str(entry.get('code', ''))
        name = str(entry.get('name') or '').strip()
        if (name and code.startswith(exchange + '.') and pattern.fullmatch(code)
                and not entry.get('delisting', False)):
            rows.append((code, name, now))
    if not rows:
        raise ValueError('证券目录为空')
    with connect_db() as db:
        # Replace this membership atomically, retaining names used by saved watchlists.
        db.execute("UPDATE symbol_kinds SET kind='inactive' WHERE symbol GLOB ? AND kind=?",
                   (exchange + '.*', kind))
        db.executemany('INSERT OR REPLACE INTO symbol_names VALUES(?,?,?)', rows)
        db.executemany('INSERT OR REPLACE INTO symbol_kinds VALUES(?,?)',
                       [(code, kind) for code, _, _ in rows])
        db.execute('INSERT OR REPLACE INTO settings VALUES(?,?)', (key, str(now)))


async def maintain_directory(bridge, connect_db, stop, connection_factory=None, markets=('CN','US')):
    def pending():
        with connect_db() as db:
            fresh = fresh_directories(db)
        return [key for key,(exchange,_,_) in DIRECTORIES.items()
                if key not in fresh and ('US' if exchange == 'US' else 'CN') in markets]

    def refresh_pending():
        keys = pending()
        if not keys:
            return
        session = connection_factory() if connection_factory else bridge
        bridge.refreshing_directories = frozenset(keys)
        try:
            for key in keys:
                if stop.is_set():
                    break
                try:
                    refresh_directory(session, connect_db, key)
                except Exception as exc:
                    LOG.warning('Could not update %s: %s', key, exc)
                bridge.refreshing_directories = bridge.refreshing_directories - {key}
        finally:
            bridge.refreshing_directories = frozenset()
            if connection_factory and session.ctx:
                session.ctx.close()

    with ThreadPoolExecutor(max_workers=1, thread_name_prefix='securities-directory') as worker:
        while not stop.is_set():
            try:
                await asyncio.get_running_loop().run_in_executor(worker, refresh_pending)
            except Exception:
                LOG.exception('Could not check securities directories')
            try:
                await asyncio.wait_for(stop.wait(), timeout=CHECK_INTERVAL)
            except asyncio.TimeoutError:
                pass


def is_subsequence(query, name):
    letters = iter(name)
    return all(letter in letters for letter in query)


def normalized_rows(db, market):
    if market == 'US':
        scope = "n.symbol GLOB 'US.*' AND (k.kind IS NULL OR k.kind IN ('stock','etf'))"
    else:
        scope = """(n.symbol GLOB 'SH.*' OR n.symbol GLOB 'SZ.*') AND (
            k.kind IN ('stock','index','etf') OR (k.kind IS NULL AND (
            n.symbol GLOB 'SH.6[0-9][0-9][0-9][0-9][0-9]' OR
            n.symbol GLOB 'SZ.[03][0-9][0-9][0-9][0-9][0-9]')))"""
    rows = [(code, name, kind or 'stock', 0)
            for code, name, kind in db.execute(f"""SELECT n.symbol, n.name, k.kind
                FROM symbol_names n LEFT JOIN symbol_kinds k USING(symbol) WHERE {scope}""")]
    if market == 'CN':
        for code, name in (('SH.560780', '半导体设备ETF广发'), ('SZ.159516', '半导体设备ETF国泰')):
            kind = db.execute('SELECT kind FROM symbol_kinds WHERE symbol=?', (code,)).fetchone()
            if kind is None or kind[0] == 'etf':
                rows.append((code, name, 'etf', 1))
    return [(code, name, kind, priority, code.lower(), name.replace(' ', '').lower())
            for code, name, kind, priority in rows]


def _rank_python(rows, query, limit):
    topic = query[:-3] if query.endswith('etf') else ''
    fuzzy = bool(re.fullmatch(r'[\u3400-\u9fff]{2,}', topic))

    def ranked():
        for code, name, kind, priority, symbol, short in rows:
            if query == symbol or query == symbol[3:]:
                rank = 0
            elif query == short:
                rank = 1
            elif symbol.startswith(query, 3) or short.startswith(query):
                rank = 2
            elif query in short or query in symbol:
                rank = 3
            elif kind == 'etf' and topic and topic in short:
                rank = 4
            elif kind == 'etf' and fuzzy and is_subsequence(topic, short):
                rank = 5
            else:
                continue
            yield rank, code, priority, name, kind

    matches = {}
    for _, code, _, name, kind in heapq.nsmallest(limit + 2 if query else 0, ranked()):
        matches.setdefault(code, {'symbol':code, 'name':name, 'kind':kind})
    return list(matches.values())[:limit]


def search_directory(bridge, connect_db, query, limit=12, market='CN'):
    query = ''.join(query.split()).lower()
    with connect_db() as db:
        versions = tuple(db.execute("SELECT key,value FROM settings WHERE key GLOB 'symbol_directory.*' ORDER BY key"))
        version = tuple((k, v) for k, v in versions if ('.US' in k) == (market == 'US'))
        fresh = {k for k, v in version if float(v) > time.time() - MAX_AGE}
        pending = {key for key, (exchange, _, _) in DIRECTORIES.items()
                   if (exchange == 'US') == (market == 'US') and key not in fresh}
        # Directory refreshes invalidate immediately. Names learned from individual quotes
        # enter the next short-lived snapshot without rebuilding it for each keystroke.
        cache = vars(bridge).setdefault('_search_rows', {})
        cached = cache.get(market)
        if cached is None or cached[0] != version or cached[1] <= time.monotonic():
            expires = time.monotonic() + 30
            rows = normalized_rows(db, market)
            cached = (version, expires, SymbolDirectory(rows) if SymbolDirectory is not None else rows)
            cache[market] = cached

    snapshot = cached[2]
    results = (snapshot.search(query, limit) if SymbolDirectory is not None
               else _rank_python(snapshot, query, limit))
    refreshing = bool(pending & bridge.refreshing_directories)
    message = ('正在更新证券目录，已显示本地匹配结果。' if refreshing else
               '证券目录暂未完整更新，已搜索本地名称。' if pending else '')
    return {'results': results, 'stale': bool(pending),
            'refreshing': refreshing, 'source': 'nas_cache', 'message': message}
