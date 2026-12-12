"""Compatibility imports for the native journal and post-fill protections."""
from nasmarket_scan_native import (
    TradeJournal as ProtectionMixin, pause_protections, protection_record, protection_tick,
    resume_protection, stop_config, stop_prices, verify_child_stop, verify_prior_stops,
)
