"""Connect SDK context callbacks to the shared Rust OpenD socket reactor."""
import atexit
import asyncio
import math
from contextvars import ContextVar
import sqlite3
import tempfile
from contextlib import closing
from pathlib import Path
import threading
import time
from functools import lru_cache

from nasmarket_scan_native import OpenDCallbacks, OpenDLifecycle, OpenDSockets, OpenDTransport, opend_context_start, opend_connect_quote, opend_handshake_ready, opend_query, opend_receive


# Protocol budgets are shared by SDK contexts and worker processes in this container.
# Leave room for other clients connected to the same OpenD.
_QUOTE_BUDGET = {3103: 54, 3203: 54, 3204: 9, 3205: 9, 3207: 9,
                 3209: 9, 3211: 27, 3212: 27, 3432: 54}
_query_scope = threading.local()
_SCAN_HISTORY = ContextVar("scan_history_request", default=False)
_HISTORY_WINDOW = 31
_SCAN_BUDGET = _QUOTE_BUDGET[3103] - 6
_QUOTA_DIR = (Path('/dev/shm') if Path('/dev/shm').is_dir() else Path(tempfile.gettempdir())) / 'nas-market-quote-budget'


class QuoteBudgetFull(Exception):
    pass


def _reserve_quote(proto_id, database=None):
    budget = _QUOTE_BUDGET.get(proto_id)
    if budget is None or (proto_id == 3103 and getattr(_query_scope, 'history_page', False)):
        return
    if database is None:
        import os
        _QUOTA_DIR.mkdir(mode=0o700, exist_ok=True)
        stat = _QUOTA_DIR.lstat()
        if _QUOTA_DIR.is_symlink() or stat.st_uid != os.getuid() or stat.st_mode & 0o077:
            raise QuoteBudgetFull('本地行情限频目录权限异常')
        database = _QUOTA_DIR / 'budget.sqlite3'
    with closing(sqlite3.connect(database, timeout=1)) as db, db:
        db.execute('PRAGMA synchronous=OFF')  # Short-lived quota state on tmpfs.
        db.execute('BEGIN IMMEDIATE')
        now = time.monotonic()
        db.execute('CREATE TABLE IF NOT EXISTS sent (proto INTEGER, at REAL)')
        db.execute('DELETE FROM sent WHERE at <= ? OR at > ?', (now - _HISTORY_WINDOW, now))
        count, first = db.execute('SELECT count(*), min(at) FROM sent WHERE proto=?',
                                  (proto_id,)).fetchone()
        blocked = [first] if count >= budget else []
        scan = proto_id == 3103 and _SCAN_HISTORY.get()
        if scan:
            # Account the same request in both windows under one SQLite lock.
            # Foreground reads still see all 54 requests in the original table.
            db.execute('CREATE TABLE IF NOT EXISTS scan_sent (at REAL)')
            db.execute('DELETE FROM scan_sent WHERE at <= ? OR at > ?', (now - _HISTORY_WINDOW, now))
            used, oldest = db.execute('SELECT count(*), min(at) FROM scan_sent').fetchone()
            if used >= _SCAN_BUDGET:
                blocked.append(oldest)
        if blocked:
            wait = max(1, math.ceil(max(blocked) + _HISTORY_WINDOW - now))
            raise QuoteBudgetFull(f'本地行情限频，请在 {wait} 秒后再试')
        if scan:
            db.execute('INSERT INTO scan_sent VALUES (?)', (now,))
        db.execute('INSERT INTO sent VALUES (?, ?)', (proto_id, now))


async def scan_history_call(fetch):
    """asyncio.to_thread carries the scan flag to the SDK's final send gate."""
    from nasmarket_scan_native import scan_throttle_delay
    token = _SCAN_HISTORY.set(True)
    try:
        for attempt in range(3):
            try:
                return await fetch()
            except Exception as exc:
                delay = scan_throttle_delay(str(getattr(exc, 'detail', exc)))
                if delay is None or attempt == 2:
                    raise
                # Let go of the symbol lock, SDK lock and SQLite transaction
                # before waiting. Re-enter through coverage checks on wakeup.
                await asyncio.sleep(delay + 0.05)
    finally:
        _SCAN_HISTORY.reset(token)


_manager_lock = threading.Lock()
_manager = None


_callbacks_lock = threading.Lock()
_callbacks = {}
_callbacks_stopping = False


def _start_callbacks(sdk):
    queue = OpenDCallbacks()
    def worker():
        try:
            queue.run(sdk)
        finally:
            with _callbacks_lock:
                _callbacks.pop(threading.current_thread(), None)
    thread = threading.Thread(target=worker, name="opend-callbacks",
                              daemon=sdk.SysConfig.get_all_thread_daemon())
    with _callbacks_lock:
        if _callbacks_stopping:
            queue.close()
            return queue
        _callbacks[thread] = queue
        try:
            thread.start()
        except BaseException:
            del _callbacks[thread]
            raise
    return queue


def _stop_callbacks():
    global _callbacks_stopping
    with _callbacks_lock:
        _callbacks_stopping = True
        workers = list(_callbacks.items())
    for _, queue in workers:
        queue.close()
    for thread, _ in workers:
        thread.join()


# Stop non-daemon callback workers before threading waits for them at interpreter exit.
threading._register_atexit(_stop_callbacks)


def _poll_sockets(manager, stopped):
    while not stopped.is_set():
        manager.poll()


def _socket_manager():
    global _manager
    with _manager_lock:
        if _manager is None:
            from moomoo.common import network_manager
            manager = OpenDSockets(network_manager)
            stopped = threading.Event()
            worker = threading.Thread(target=_poll_sockets, args=(manager, stopped),
                                      name="opend-sockets", daemon=True)
            worker.start()

            def shutdown():
                stopped.set()
                worker.join()

            atexit.register(shutdown)
            _manager = manager
        return _manager


@lru_cache(maxsize=2)
def _receiver_class(factory):
    from moomoo.common import open_context_base
    from . import opend_handshake as handshake

    class NativeBase(open_context_base.OpenContextBase):
        def __init__(self, host, port, is_encrypt=None, is_async_connect=False, ai_type=0):
            opend_context_start(self, open_context_base, _socket_manager, host, port,
                                is_encrypt, is_async_connect, ai_type)

        def _new_callback_executor(self):
            return _start_callbacks(open_context_base)

        def handle_push(self, conn_id, proto_id, serial_no, rsp_pb, err, msg):
            if err is open_context_base.PacketErr.Ok:
                self._callback_executor.push(self, proto_id, serial_no, rsp_pb)

        def packet_callback(self, proto_id, serial_no, rsp_pb):
            return OpenDCallbacks.deliver(self, open_context_base, proto_id, serial_no, rsp_pb)

        def close(self, reason=open_context_base.CloseReason.Close):
            return OpenDLifecycle.close(self, open_context_base, reason)

        def _connect_sync(self):
            return OpenDLifecycle.connect(self, open_context_base)

        def _init_connect_sync(self):
            return OpenDLifecycle.initialize(self, open_context_base)

        def on_connect(self, conn_id, conn_info):
            return OpenDLifecycle.connected(self, open_context_base, conn_info)

        def on_disconnect(self, conn_id, reason, msg):
            return OpenDLifecycle.disconnected(self, open_context_base, reason, msg)

        def _wait_reconnect(self, wait_reconnect_interval=6):
            return OpenDLifecycle.schedule(self, open_context_base, wait_reconnect_interval)

        def _reconnect(self):
            return OpenDLifecycle.reconnect(self, open_context_base)

    class Context(factory, NativeBase):
        def _send_init_connect_sync(self):
            config = open_context_base.SysConfig
            ret, msg, reply = self._query_sync(
                handshake.pack_init, handshake.unpack_init,
                client_ver=int(config.get_client_ver()), client_id=str(config.get_client_id()),
                recv_notify=True, is_encrypt=self.is_encrypt(), push_proto_fmt=config.get_proto_fmt(),
                ai_type=self._ai_type,
            )
            if ret == open_context_base.RET_OK:
                self._handle_init_connect_rsp(reply)
            return ret, msg

        def _handle_init_connect_rsp(self, data):
            with self._lock:
                return opend_handshake_ready(self, open_context_base, data)

        def keep_alive(self):
            return self._query_async(handshake.pack_keep, handshake.unpack_keep, conn_id=self._opend_conn_id)

        def _get_sync_query_processor(self, pack_func, unpack_func):
            def query(**kwargs):
                previous = getattr(_query_scope, 'history_page', False)
                _query_scope.history_page = bool(kwargs.get('next_req_key'))
                try:
                    return opend_query(self, open_context_base, pack_func, unpack_func, kwargs, 'connected')
                except (QuoteBudgetFull, sqlite3.Error) as exc:
                    return open_context_base.RET_ERROR, str(exc), None
                finally:
                    _query_scope.history_page = previous
            return query

        def _query_sync(self, pack_func, unpack_func, **kwargs):
            try:
                return opend_query(self, open_context_base, pack_func, unpack_func, kwargs, 'sync')
            except (QuoteBudgetFull, sqlite3.Error) as exc:
                return open_context_base.RET_ERROR, str(exc), None

        def _query_async(self, pack_func, unpack_func, **kwargs):
            return opend_query(self, open_context_base, pack_func, unpack_func, kwargs, 'async')

        def on_recv(self, conn_id, data):
            with self._lock:
                OpenDTransport.receive(self, open_context_base, conn_id, data)

        def on_tick(self, conn_id, now):
            with self._lock:
                OpenDTransport.tick(self, open_context_base, now)

        def _check_req_timeout(self):
            OpenDTransport.expire(self, open_context_base)

        def _pop_all_req_info(self, err):
            with self._lock:
                OpenDTransport.disconnect(self, err)

        def can_send_proto(self, proto_id):
            with self._lock:
                allowed = OpenDTransport.can_send(self, open_context_base, proto_id)
                if allowed:
                    _reserve_quote(proto_id)
                return allowed

        def _handle_recv(self):
            opend_receive(self, open_context_base)

    # The SDK uses the class name in market authorization errors.
    Context.__name__ = factory.__name__
    return Context


def packet_context(factory):
    if isinstance(factory, type) and (factory.__module__, factory.__name__) in {
        ('moomoo.quote.open_quote_context', 'OpenQuoteContext'),
        ('moomoo.trade.open_trade_context', 'OpenSecTradeContext'),
    }:
        return _receiver_class(factory)
    return factory


def connect_quote_context(factory, timeout=None, **kwargs):
    return opend_connect_quote(lambda: packet_context(factory)(is_async_connect=True, **kwargs), timeout, time)
