"""Validity of monitor tasks is independent of market sessions and notification delivery."""

# Last representable wall time in Beijing, 9999-12-31 23:59:59 +08:00.
MAX_EXPIRY = 253402271999


def normalize_validity(value, now=None):
    if value is None:
        return {'mode': 'always'}
    if not isinstance(value, dict) or value.get('mode') not in ('once', 'always', 'until'):
        raise ValueError('有效期须为一次性、一直有效或指定截止时间')
    mode = value['mode']
    if mode != 'until':
        if set(value) != {'mode'}:
            raise ValueError('仅指定截止时间时可填写 expires_at')
        return {'mode': mode}
    end = value.get('expires_at')
    if set(value) != {'mode', 'expires_at'} or type(end) is not int or not 0 < end <= MAX_EXPIRY:
        raise ValueError('expires_at 须为 UTC 时间戳（整数秒）')
    if now is not None and end <= now:
        raise ValueError('截止时间须晚于当前时间')
    return {'mode': mode, 'expires_at': end}


def validity_status(monitor, now):
    validity = monitor.get('validity') or {}
    if validity.get('mode') == 'once' and monitor.get('triggered_event_id'):
        return 'triggered'
    if validity.get('mode') == 'until' and now >= validity['expires_at']:
        return 'expired'
    return 'active'


def stop_monitor(monitor):
    monitor.update(enabled=False, next_run=0, force_run=False)
