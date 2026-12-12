"""Verify Alpaca transport bindings without vendor access or real credentials."""
import io
import json
import unittest
from datetime import datetime
from unittest.mock import Mock
from urllib.error import HTTPError, URLError

from app.alpaca_data import AlpacaData, ET, NoRedirect, local_time


class AlpacaHttpTests(unittest.TestCase):
    def setUp(self):
        self.provider = AlpacaData('fixture-key', 'fixture-secret')
        self.origin = 'https://example.invalid'
        self.assertTrue(any(isinstance(handler, NoRedirect) for handler in self.provider._http.handlers))
        self.provider._http.open = Mock()

    def test_read_and_decode_error_close_body(self):
        reader = self.provider._http.open
        valid, broken = io.BytesIO(b'{"value":9007199254740993}'), io.BytesIO(b'{')
        reader.side_effect = [valid, broken]
        value = self.provider._get(self.origin, '/v2/assets', {'symbol': 'A B', 'filter': 'x&y'})
        self.assertEqual(value['value'], 9007199254740993)
        self.assertTrue(valid.closed)
        request, = reader.call_args.args
        self.assertEqual(request.full_url, self.origin + '/v2/assets?symbol=A+B&filter=x%26y')
        self.assertEqual(reader.call_args.kwargs, {'timeout': 20})
        self.assertEqual(request.get_method(), 'GET')
        self.assertEqual(request.get_header('Apca-api-key-id'), 'fixture-key')
        with self.assertRaises(json.JSONDecodeError):
            self.provider._get(self.origin, '/v2/assets')
        self.assertTrue(broken.closed)
        self.assertEqual(reader.call_count, 2)

    def test_http_status_hides_upstream_body_and_query(self):
        for status, detail in [(401, '凭证无效'), (403, '请检查凭证及所选行情 feed 的订阅权限'),
                               (429, '已达到请求限额，请稍后刷新'), (302, '请求失败'), (503, '请求失败')]:
            with self.subTest(status=status):
                body = io.BytesIO(b'private response')
                failure = HTTPError(self.origin, status, 'private upstream reason', {}, body)
                self.provider._http.open.side_effect = failure
                with self.assertRaises(ValueError) as caught:
                    self.provider._get(self.origin, '/v2/calendar', {'query': 'private'})
                self.assertTrue(body.closed)
                error = caught.exception
                self.assertEqual(str(error), f'Alpaca /v2/calendar HTTP {status}，{detail}')
                self.assertTrue(error.__suppress_context__)
                self.assertIsNone(error.__cause__)
                self.assertIs(error.__context__, failure)

    def test_unavailable_keeps_cause(self):
        for cause in [URLError('offline'), TimeoutError('slow'), OSError('disconnected')]:
            self.provider._http.open.side_effect = cause
            with self.assertRaisesRegex(RuntimeError, '^Alpaca 行情服务暂不可达$') as caught:
                self.provider._get(self.origin, '/v2/assets')
            self.assertIs(caught.exception.__cause__, cause)

    def test_new_york_fold_and_iso_compatibility(self):
        for raw in ['2024-11-03T05:30:00.123456789Z', '2024-11-03T06:30:00.123456789Z',
                    '2024-03-10T07:00:00Z', '2024-07-15T15:24:59.1+08:00',
                    '1960-01-01T00:00:00.999999999Z', '2024-W10-1T16:00:00+0000']:
            with self.subTest(timestamp=raw):
                expected = datetime.fromisoformat(raw.replace('Z', '+00:00')).astimezone(ET)
                actual = local_time(raw)
                self.assertEqual(actual.isoformat(), expected.isoformat())
                self.assertEqual(actual.fold, expected.fold)
                self.assertIs(actual.tzinfo, ET)
        with self.assertRaisesRegex(ValueError, '缺少时区'):
            local_time('2024-11-03T01:30:00')
        with self.assertRaises(ValueError):
            local_time('2024-11-03T01:30:60Z')
