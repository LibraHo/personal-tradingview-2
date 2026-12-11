"""Read-only gateway bindings for Rust contract selection and position sizing."""
from nasmarket_scan_native import nearest_option, option_size


class OptionToolsMixin:
    def nearest_option(self, code, expiry, direction):
        return nearest_option(self, code, expiry, direction)

    def option_size(self, acc, env, code, side, fraction, limit):
        return option_size(self, acc, env, code, side, fraction, limit)
