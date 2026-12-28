"""HTTP adapter to the in-process Rust news service and read-only agent API."""
from pathlib import Path
from functools import lru_cache
from fastapi import Depends, HTTPException, Request
from fastapi.responses import HTMLResponse, Response
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer

HEADERS = {'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff',
           'Cross-Origin-Resource-Policy': 'same-origin'}
PLAN_ROUTES = frozenset(('snapshot', 'plans', 'checks', 'analysis', 'analysis/status'))
ENDPOINTS = ('', 'groups', 'watchlist', 'events', 'calendar', 'plans', 'checks', 'analysis',
             'analysis/status', 'interpretations', 'status', 'health', 'live', 'snapshot',
             'quotes', 'quotes/live', 'bars')
bearer = HTTPBearer(auto_error=False)


@lru_cache(maxsize=1)
def page():
    root = Path(__file__).with_name('news')
    def load(filename):
        return (root / filename).read_text(encoding='utf-8')
    return (load('index.html').replace('/*STYLES*/', load('news.css') + '\n' + load('desk.css'))
            .replace('/*APP*/', load('news.js')).replace('/*DESK*/', load('desk.js')))


def install(app, db):
    from nasmarket_scan_native import scoped_token_read, scoped_require

    @app.get('/news', include_in_schema=False)
    @app.get('/news/chart', include_in_schema=False)
    @app.get('/news/desk', include_in_schema=False)
    def news_workspace():
        return HTMLResponse(page(), headers={**HEADERS, 'Content-Security-Policy':
            "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; "
            "script-src 'self' 'unsafe-inline'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'"})

    def same_site(request: Request, write=False):
        origin = request.headers.get('origin')
        if (request.headers.get('sec-fetch-site') == 'cross-site'
                or ((write or origin) and origin != str(request.base_url).rstrip('/'))):
            raise HTTPException(403, '请从 NAS Market 页面操作')

    def call(request, route, command='', agent=False):
        from nasmarket_news import news_request
        code, data = news_request(route, request.url.query, command, agent)
        return Response(data, status_code=code, media_type='application/json', headers=HEADERS)

    def browser_read(request: Request):
        same_site(request)
        return call(request, request.url.path[len('/api/news/'):])

    def agent_read(request: Request, credential: HTTPAuthorizationCredentials | None = Depends(bearer)):
        route = request.url.path[len('/api/v1/news/'):]
        scoped_require(scoped_token_read(db, credential), 'GET', request.url.path, route in PLAN_ROUTES)
        return call(request, route, agent=True)

    for route in ENDPOINTS:
        suffix = '/' + route if route else ''
        label = 'news_' + (route.replace('/', '_') or 'list')
        app.add_api_route('/api/news' + suffix, browser_read, methods=['GET'],
                          name=label, include_in_schema=False)
        app.add_api_route('/api/v1/news' + suffix, agent_read, methods=['GET'],
                          name='agent_' + label, tags=['Market news'])

    @app.post('/api/news/collection', include_in_schema=False)
    @app.post('/api/news/analysis', include_in_schema=False)
    def control(request: Request):
        same_site(request, write=True)
        route = request.url.path.rsplit('/', 1)[1]
        key = 'x-market-analysis' if route == 'analysis' else 'x-market-collector'
        command = request.headers.get(key)
        if not command:
            raise HTTPException(400, '缺少操作')
        return call(request, route, command)
