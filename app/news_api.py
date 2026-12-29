"""HTTP adapter to the in-process Rust news service and read-only agent API."""
from fastapi import Depends, HTTPException, Request
from fastapi.responses import RedirectResponse, Response
from urllib.parse import urlencode
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer

HEADERS = {'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff',
           'Cross-Origin-Resource-Policy': 'same-origin'}
PLAN_ROUTES = frozenset(('snapshot', 'plans', 'checks', 'analysis', 'analysis/status'))
ENDPOINTS = ('', 'groups', 'watchlist', 'events', 'calendar', 'plans', 'checks', 'analysis',
             'analysis/status', 'interpretations', 'status', 'health', 'live', 'snapshot',
             'quotes', 'quotes/live', 'bars')
bearer = HTTPBearer(auto_error=False)


def install(app, db):
    from nasmarket_scan_native import scoped_token_read, scoped_require

    @app.get('/news', include_in_schema=False)
    @app.get('/news/chart', include_in_schema=False)
    @app.get('/news/desk', include_in_schema=False)
    def news_workspace(request: Request):
        view = {'/news/desk': 'plans', '/news/chart': 'event'}.get(request.url.path, 'feed')
        params = {'news': view}
        if view == 'event':
            params.update(period='1d', mode='regular')
            params.update({k: request.query_params[k] for k in ('symbol', 'title', 'day') if k in request.query_params})
        return RedirectResponse('/chart?' + urlencode(params), status_code=307, headers=HEADERS)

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
