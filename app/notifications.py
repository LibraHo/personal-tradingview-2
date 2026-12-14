"""Durable, channel-independent delivery of scanner events. No market subscriptions."""
import sys
import asyncio
from .scan_io import drive
from .entry_urls import event_chart_url
from nasmarket_scan_native import (
    notification_collect as _native_collect, notification_deliver as _native_deliver,
    notification_recover as _native_recover, notification_init, notification_worker, notification_enqueue,
    notification_prepare, notification_dispatch, notification_poll, notification_attempt,
    monitor_start_message, notification_message, notification_send_webhook,
    notification_profile_save, notification_profile_delete, notification_profile_test,
    notification_public, notification_list,
    notification_legacy_route as legacy_route, notification_subscribed as subscribed,
    notification_monitor_routes, notification_channel_configs as channel_configs, notification_queue_signal, notification_set_routes,
)
import json
import logging
import sqlite3
from pathlib import Path
import time
import urllib.error
import urllib.request
import uuid
from .monitor_sessions import scope_markets


_host = sys.modules[__name__]


class Rejected(Exception):
    """The provider explicitly rejected this request (safe to retry)."""


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def _proxy_send(request, limit):
    # urllib applies this installation's platform proxy policy, including CONNECT authentication.
    with urllib.request.build_opener(_NoRedirect).open(request, timeout=15) as response:
        return response.read(limit) if limit else b''


def send_mail(settings, message):
    """SMTP transport only. The Rust worker owns validation, queueing and receipts."""
    import smtplib
    import ssl
    from email.message import EmailMessage
    mail = EmailMessage()
    mail['From'] = settings['sender']
    mail['To'] = settings['recipient']
    mail['Subject'] = ' '.join(message['title'].splitlines())
    mail.set_content(message['body'])
    context = ssl.create_default_context()
    host, port = settings['host'], int(settings['port'])
    if port not in (465, 587):
        raise Rejected('不支持的邮件端口')
    try:
        client = (smtplib.SMTP_SSL(host, port, timeout=15, context=context)
                  if port == 465 else smtplib.SMTP(host, port, timeout=15))
        try:
            if port == 587:
                client.starttls(context=context)
            client.login(settings['sender'], settings['password'])
            client.send_message(mail)
        finally:
            # A failure during QUIT after DATA was accepted must not trigger a duplicate.
            client.close()
    except smtplib.SMTPAuthenticationError:
        raise Rejected('邮件认证失败，请检查 SMTP 授权码') from None
    except smtplib.SMTPRecipientsRefused:
        raise Rejected('收件邮箱被拒绝') from None
    except (ssl.SSLCertVerificationError, smtplib.SMTPNotSupportedError):
        raise Rejected('邮件服务器安全连接失败') from None
    except smtplib.SMTPResponseException:
        raise Rejected('邮件服务器拒绝请求') from None


def send_webhook(credentials, message, config):
    return notification_send_webhook(credentials, message, config, Rejected, _proxy_send)


def dispatch(secret, config, stored_message, event):
    return notification_dispatch(_host, secret, config, stored_message, event)


def format_event(event):
    return notification_message(event, event_chart_url)


ROUTES_SCHEMA, CHANNEL_SCHEMA = Path(__file__).with_name('notification_schema.sql').read_text().split(';', 1)


def queue_scan_signal(db, event, cursor):
    return notification_queue_signal(db, event, cursor, format_event, Notifications.enqueue)


def prepare_notice(event):
    return notification_prepare(_host, event)


def start_message(monitor):
    return monitor_start_message(monitor, time.time, scope_markets)


def set_monitor_routes(db, monitor_id, ids, *, new_monitor=None):
    return notification_set_routes(db, monitor_id, ids, new_monitor, time.time, start_message, Notifications.enqueue)


class Notifications:
    def __init__(self, db, path=None):
        self.db = db
        self.path = path

    def init(self, recover=False):
        notification_init(_host, self, recover)

    public = staticmethod(notification_public)

    def _list(self, view):
        with self.db() as db:
            return notification_list(db, view)

    def channels(self):
        return self._list('channels')

    def profiles(self):
        return self._list('profiles')

    def monitors(self):
        return self._list('monitors')

    def profile_choices(self):
        return self._list('choices')

    def monitor_routes(self, ident=None):
        """Only expose selectable profile IDs and readiness on monitoring pages."""
        with self.db() as db:
            return notification_monitor_routes(db, ident)

    def save(self, body, ident=None):
        with self.db() as db:
            return notification_profile_save(_host, db, body, ident)

    def delete(self, ident):
        with self.db() as db:
            notification_profile_delete(_host, db, ident)

    @staticmethod
    def enqueue(db, channel, event_id, message):
        return notification_enqueue(_host, db, channel, event_id, message)

    def test(self, ident):
        with self.db() as db:
            return notification_profile_test(_host, db, ident)

    def collect(self):
        notification_poll(_host, self)

    def deliver_one(self):
        notification_attempt(_host, self)

    def records(self):
        return self._list('records')

    async def run(self):
        await drive(notification_worker(_host, self))
