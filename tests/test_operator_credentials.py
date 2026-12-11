import hashlib
import json
import os
import stat
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Barrier

from app.operator_credentials import OperatorCredentials


@unittest.skipUnless(OperatorCredentials.__module__.startswith(('nasmarket_scan_native','builtins')),
                     'requires the native trading credential store')
class OperatorCredentialTests(unittest.TestCase):
    def test_existing_password_and_new_record_round_trip_with_v1_algorithm(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            password = '示例设备密码🏦' * 4
            salt = bytes(range(16))
            def old_digest(salt):
                return hashlib.pbkdf2_hmac('sha256',password.encode(),salt,600000).hex()
            original = json.dumps(dict(hash=old_digest(salt),salt=salt.hex()),indent=2).encode()
            auth = root/'auth.json'
            auth.write_bytes(original)
            reader = OperatorCredentials(root)
            self.assertFalse(reader.setup_required())
            self.assertEqual(reader.verify(password),(200,''))
            self.assertEqual(reader.verify('wrong')[0],403)
            self.assertEqual(reader.verify('🟢'*257)[0],400)
            self.assertEqual(auth.read_bytes(),original)
            self.assertFalse((root/'setup-code.txt').exists())

            other = root/'new'
            writer = OperatorCredentials(other)
            setup = other/'setup-code.txt'
            self.assertRegex(setup.read_text(),r'^[A-Za-z0-9_-]{43}$')
            self.assertEqual(stat.S_IMODE(setup.stat().st_mode),0o600)
            self.assertEqual(writer.verify(password)[0],409)
            self.assertEqual(writer.setup('wrong',password)[0],403)
            self.assertEqual(writer.setup(setup.read_text(),'🟢'*11)[0],400)
            self.assertEqual(writer.setup(setup.read_text(),password),(200,''))
            self.assertFalse(setup.exists())
            created = other/'auth.json'
            self.assertEqual(stat.S_IMODE(created.stat().st_mode),0o600)
            record = json.loads(created.read_text())
            self.assertEqual(set(record),{'hash','salt'})
            self.assertEqual(record['hash'],old_digest(bytes.fromhex(record['salt'])))
            self.assertEqual(OperatorCredentials(other).verify(password),(200,''))

    def test_concurrent_initialization_publishes_one_complete_record(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            barrier = Barrier(4)
            def initialize(i):
                store = OperatorCredentials(path)
                code = (path/'setup-code.txt').read_text()
                barrier.wait(timeout=5)
                return store.setup(code, f'fixture-password-{i}')
            with ThreadPoolExecutor(max_workers=4) as workers:
                outcomes = list(workers.map(initialize,range(4)))
            statuses = [v[0] for v in outcomes]
            self.assertEqual(sorted(statuses),[200,409,409,409])
            self.assertEqual(os.listdir(path),['auth.json'])
            winner = statuses.index(200)
            self.assertEqual(OperatorCredentials(path).verify(f'fixture-password-{winner}'),(200,''))
