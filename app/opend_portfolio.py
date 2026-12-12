"""SDK protobuf callback boundary for read-only account requests."""
from nasmarket_scan_native import (
    opend_selected_orders as selected_orders,
    opend_pack_positions as _pack_positions, opend_read_positions as positions, opend_positions_page,
    opend_pack_orders as _pack_orders, opend_read_orders as orders, opend_orders_page,
    opend_pack_funds as _pack_funds, opend_read_funds as funds, opend_funds_page,
    opend_pack_capacity as _pack_capacity, opend_read_capacity as capacity, opend_capacity_page,
    opend_pack_fills as _pack_fills, opend_read_fills as fills, opend_fills_page,
)


def _unpack_positions(reply):
    return opend_positions_page(reply.SerializePartialToString())


def _unpack_orders(reply):
    return opend_orders_page(reply.SerializePartialToString())


def _unpack_funds(reply):
    return opend_funds_page(reply.SerializePartialToString())


def _unpack_capacity(reply):
    return opend_capacity_page(reply.SerializePartialToString())


def _unpack_fills(reply):
    return opend_fills_page(reply.SerializePartialToString(), False)


def _unpack_history(reply):
    return opend_fills_page(reply.SerializePartialToString(), True)
