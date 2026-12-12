"""Broker contracts and trusted deployment-time selection."""
from __future__ import annotations

import os
import re
import sys
from dataclasses import dataclass
from datetime import date, datetime
from importlib import import_module
from typing import Callable, Protocol

from nasmarket_scan_native import (
    BROKER_CAPABILITIES as CAPABILITIES, broker_directory, broker_provider, trading_factory,
)


class TradeError(Exception):
    pass


class BrokerRejected(TradeError):
    pass


class BrokerUncertain(Exception):
    pass


STOCK_SYMBOL = re.compile(r'^US\.[A-Z][A-Z0-9.]{0,11}$')
OPTION_SYMBOL = re.compile(r'^US\.[A-Z][A-Z0-9.]{0,11}\d{6}[CP]\d{1,10}$')
SYMBOL = re.compile(r'^US\.(?:[A-Z][A-Z0-9.]{0,11}|[A-Z][A-Z0-9.]{0,11}\d{6}[CP]\d{1,10})$')


class ArchiveError(Exception):
    """An archive diagnostic suitable for the user."""


class ArchiveBroker(Protocol):
    def accounts(self) -> list[dict]: ...
    def archive_positions(self, account: str) -> list[dict]: ...
    def archive_fills(self, account: str, start: date, end: date, as_of: datetime) -> list[dict]: ...
    def close(self) -> None: ...


class TradingBroker(Protocol):
    generation: int

    def accounts(self) -> list[dict]: ...
    def positions(self, acc: str, env: str) -> list[dict]: ...
    def funds(self, acc: str, env: str) -> list[dict]: ...
    def orders(self, acc: str, env: str, refresh: bool = True) -> list[dict]: ...
    def capacity(self, order: dict, order_id: str | None = None) -> dict: ...
    def unlock(self, password: str | None = None, lock: bool = False) -> None: ...
    def quote(self, symbol: str) -> dict: ...
    def option_chain(self, symbol: str, expiry: str = '') -> dict: ...
    def place(self, order: dict, remark: str) -> list[dict]: ...
    def modify(self, order: dict, cancel: bool = False) -> list[dict]: ...
    def close(self) -> None: ...


class InactiveBroker:
    generation = 0

    def accounts(self):
        return []

    def close(self):
        pass

    def __getattr__(self, name):
        raise TradeError('当前未启用券商交易接口')


@dataclass(frozen=True)
class BrokerConfig:
    source_id: str
    capabilities: frozenset[str]
    factory: Callable

    def trading_directory(self, base):
        return broker_directory(self.source_id, base)

    def trading_broker(self):
        return trading_factory(self, InactiveBroker)()


def _opend_factory():
    from .opend_broker import OpenDBroker
    return OpenDBroker


def _external_factory(module, name):
    return getattr(import_module(module), name)


def broker_config(injected=None):
    """Resolve provider identity before accessing its databases or opening a session."""
    return BrokerConfig(*broker_provider(sys.modules[__name__], injected, lambda: injected))
