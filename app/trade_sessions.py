"""Single-operator session state shared by trading HTTP, chart WebSocket and strategy polling."""
try:
    from nasmarket_scan_native import TradingSessions
except ImportError:
    from collections import deque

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
