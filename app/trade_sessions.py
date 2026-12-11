"""Single-operator session state shared by trading HTTP, chart WebSocket and strategy polling."""
try:
    from nasmarket_scan_native import TradingSessions, trading_owner
except ImportError:
    import hashlib
    import hmac
    from collections import deque

    def trading_owner(cookie):
        return hashlib.sha256(cookie.encode()).hexdigest()

    class TradingSessions:
        def __init__(self):
            self.current = {}
            self.attempts = deque()

        def admit(self, now):
            while self.attempts and now - self.attempts[0] > 300:
                self.attempts.popleft()
            if len(self.attempts) >= 10:
                return False
            self.attempts.append(now)
            return True

        def replace(self, owner, csrf, now):
            self.current = {owner: {'csrf': csrf, 'expires': now + 8 * 3600}}
            self.attempts.clear()

        def valid(self, owner, now):
            session = self.current.get(owner)
            if session and session['expires'] > now:
                return dict(session)
            return None

        def revoke(self, owner):
            self.current.pop(owner, None)

        def expire(self, now):
            if any(s['expires'] <= now for s in self.current.values()):
                self.current.clear()

        def authorize(self, route, length, source, credentials, now):
            scheme, method, path = route
            origin, host, public_origin, cross_site = source
            cookie, csrf = credentials
            if scheme != 'https':
                return 426, '交易页面必须使用 HTTPS', None, False
            if length is None:
                return 400, '请求长度无效', None, False
            limit = 524288 if path.startswith(('/api/market/review/', '/api/v1/review/')) else 32768
            if length > limit:
                return 413, '请求过大', None, False
            if path.startswith(('/api/drawings/', '/api/v1/')):
                return 200, '', None, path.startswith('/api/drawings/')
            if method not in {'GET', 'HEAD', 'OPTIONS'}:
                if not origin or origin not in (f'https://{host}', public_origin) or cross_site:
                    return 403, '请从交易页面发起操作', None, False
            public = path in {'/api/trade/auth','/api/trade/login','/api/trade/setup'}
            public |= path == '/api/market/settings/theme' and method in {'GET','PUT'}
            if path.startswith('/api/') and not public:
                key = trading_owner(cookie)
                session = self.valid(key, now)
                if not session:
                    return 401, '请先登录交易平台', None, False
                if method not in {'GET','HEAD'} and not hmac.compare_digest(csrf.encode(), session['csrf'].encode()):
                    return 403, '登录状态已变化，请刷新页面', None, False
                return 200, '', key, False
            return 200, '', None, False
