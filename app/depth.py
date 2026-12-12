"""On-demand US book snapshots. No trading context, no overnight recording."""
import os
import threading
import time
from datetime import datetime
from zoneinfo import ZoneInfo

from . import opend_order_flow
from .market_flow import ticker_rows

from nasmarket_scan_native import depth_levels as levels, depth_channel, depth_read, depth_release


def us_book_timestamp(value):
    if not value or value == 'N/A':
        return None
    try:
        dt = datetime.fromisoformat(str(value))
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=ZoneInfo('America/New_York'))
        return dt.timestamp()
    except (ValueError, OSError, OverflowError):
        return None


class DepthFeed:
    def __init__(self, subtype="ORDER_BOOK"):
        self.subtype = subtype
        self.lock = threading.Lock()
        self.ctx = None
        self.subscriptions = {}
        self.cache = {}
        self.states = {}

    def ensure(self):
        if self.ctx is None:
            import moomoo as mm
            rsa = os.getenv('OPEND_RSA_FILE', '')
            if rsa:
                mm.SysConfig.enable_proto_encrypt(True)
                mm.SysConfig.set_init_rsa_file(rsa)
            from .opend_connection import connect_quote_context
            self.ctx = connect_quote_context(mm.OpenQuoteContext,host=os.getenv('OPEND_HOST', 'host.docker.internal'),
                port=int(os.getenv('OPEND_PORT', '11111')), is_encrypt=bool(rsa))
        return self.ctx

    def subscribe(self, ctx, symbol, now, mm):
        depth_channel(self, ctx, symbol, now, mm)

    def read_ticks(self, symbol):
        import moomoo as mm
        return depth_read(self, symbol, True, mm)

    def read(self, symbol):
        import moomoo as mm
        return depth_read(self, symbol, False, mm)

    def cleanup(self):
        depth_release(self, False)

    def close(self):
        depth_release(self, True)
