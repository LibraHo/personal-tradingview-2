"""SDK callback names for the Rust command adapter on the existing connection."""
from nasmarket_scan_native import (
    opend_lock_accepted, opend_modify_page, opend_place_page,
    opend_pack_lock as _pack_lock, opend_pack_modify as _pack_modify,
    opend_pack_place as _pack_place, opend_set_lock as set_lock,
    opend_submit_modify as modify, opend_submit_place as place,
)

from . import opend_accounts
from .broker_provider import BrokerRejected, BrokerUncertain


def _unpack_lock(reply):
    return (0 if opend_lock_accepted(reply.SerializePartialToString()) else -1), '', None


def _unpack_modify(reply):
    return opend_modify_page(reply.SerializePartialToString())


def _unpack_place(reply):
    return opend_place_page(reply.SerializePartialToString())
