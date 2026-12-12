"""OpenD SDK adapter for trading and read-only account archives."""
import re
import time
from datetime import date, datetime
from zoneinfo import ZoneInfo

from . import opend_accounts, opend_commands, opend_options, opend_portfolio, opend_trade_quote
from .broker_provider import ArchiveError, BrokerRejected, BrokerUncertain, TradeError, STOCK_SYMBOL, OPTION_SYMBOL, SYMBOL
from .ledger import OPTION, SYMBOL as LEDGER_SYMBOL

from nasmarket_scan_native import (OpenDBrokerAdapter, archive_time as _archive_time, archive_fill as fill, archive_finite as finite,
                                   archive_instrument as instrument, archive_position as position,
                                   broker_records as records, opend_option_book, opend_ticket_quote)

ET = ZoneInfo('America/New_York')
_US_STOCK = re.compile(LEDGER_SYMBOL['US'])


class OpenDBroker(OpenDBrokerAdapter):
    source_id = 'opend'
    capabilities = {'trading', 'archive'}

    def __init__(self):
        self.ctx = None
        self.quote_ctx = None
        self.generation = 0
        self.security_types = {}
        self.option_metadata = {}

    def option_chain(self, symbol, expiry=''):
        return super().option_chain(symbol, expiry)
