"""Local operator credentials for source installations and the TLS gateway."""
try:
    from nasmarket_scan_native import OperatorCredentials
except ImportError:
    import hashlib
    import hmac
    import json
    import os
    import secrets

    class OperatorCredentials:
        def __init__(self, root):
            self.auth = root / 'auth.json'
            self.bootstrap = root / 'setup-code.txt'
            if not self.auth.exists() and not self.bootstrap.exists():
                fd = os.open(self.bootstrap, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                with os.fdopen(fd, 'w') as f:
                    f.write(secrets.token_urlsafe(32))

        def setup_required(self):
            return not self.auth.exists()

        @staticmethod
        def digest(password, salt):
            return hashlib.pbkdf2_hmac('sha256', password.encode(), bytes.fromhex(salt), 600000).hex()

        def setup(self, code, password):
            if self.auth.exists():
                return 409, '平台已初始化，请使用平台密码登录'
            if not self.bootstrap.exists() or not hmac.compare_digest(code, self.bootstrap.read_text().strip()):
                return 403, '初始化码不正确'
            if not 12 <= len(password) <= 256:
                return 400, '平台密码须为 12 至 256 个字符；请与交易密码分开设置'
            salt = secrets.token_hex(16)
            hashed = self.digest(password, salt)
            fd = os.open(self.auth, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, 'w') as f:
                json.dump({'salt':salt, 'hash':hashed}, f)
            self.bootstrap.unlink()
            return 200, ''

        def verify(self, password):
            if not self.auth.exists():
                return 409, '请先初始化交易平台'
            cfg = json.loads(self.auth.read_text())
            if len(password) > 256:
                return 400, '平台密码不正确'
            if not hmac.compare_digest(self.digest(password, cfg['salt']), cfg['hash']):
                return 403, '平台密码不正确'
            return 200, ''
