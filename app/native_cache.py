"""Optional local Rust reader. The public route owns auth, freshness and decoding."""
import http.client
import json
import os
from pathlib import Path
from urllib.parse import urlencode

PORT = os.getenv('NAS_MARKET_CACHE_PORT')


def read(database, scope, key, since, limit):
    symbol, period, mode = key
    query = urlencode(dict(database=str(Path(database).resolve()), scope=scope, symbol=symbol,
                           period=period, mode=mode, since=since, limit=limit))
    try:
        port = int(PORT)
    except (TypeError, ValueError):
        return None
    if not 1 <= port <= 65535:
        return None
    connection = http.client.HTTPConnection('127.0.0.1', port, timeout=6)
    try:
        connection.request('GET', '/internal/cache/bars?' + query)
        response = connection.getresponse()
        if response.status == 200:
            rows = json.loads(response.read())
            if isinstance(rows, list) and all(
                isinstance(row, dict) and row.get('scope') == scope
                and (row.get('symbol'), row.get('period'), row.get('mode')) == key
                for row in rows
            ):
                return rows
    except (OSError, http.client.HTTPException, ValueError):
        pass
    finally:
        connection.close()
    return None
