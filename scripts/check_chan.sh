#!/usr/bin/env bash
# Offline acceptance. No broker, deployment, NAS restart or remote storage.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test --locked --manifest-path native/chan/Cargo.toml
cargo build --locked --release --manifest-path native/scan/Cargo.toml
folder=$(mktemp -d)
trap 'rm -f "$folder/nasmarket_scan_native.so"; rmdir "$folder"' EXIT
ln -s "${CARGO_TARGET_DIR:-$PWD/native/scan/target}/release/libnasmarket_scan_native.so" "$folder/nasmarket_scan_native.so"
export PYTHONPATH="$folder:$PWD:$PWD/tests"
"${PYTHON:-python}" -c 'import nasmarket_scan_native as n,sys; assert n.__file__==sys.argv[1]; print(n.__file__)' "$folder/nasmarket_scan_native.so"
"${PYTHON:-python}" -m unittest test_chan_geometry test_chan_scan test_chan_service test_structure_liquidity test_analysis_drawings \
    test_market_analysis test_scan_api test_monitor_sessions test_hour_aggregation test_hour_periods \
    test_native_calendar test_native_hour_bars test_openclaw_scan_client \
    test_analysis_sample_parity test_scan_operand_parity test_scan_decision_parity \
    test_scan_signal_parity test_scan_history_evaluation_parity
"${PYTHON:-python}" scripts/check_chan_scenarios.py >/dev/null
echo 'Mirrored Chan scenarios passed (14 snapshots)'
cargo build --manifest-path native/browser/Cargo.toml --release --locked --target wasm32-unknown-unknown
cmp "${CARGO_TARGET_DIR:-$PWD/native/browser/target}/wasm32-unknown-unknown/release/nas_market_browser.wasm" web/src/wasm/browser.wasm
for name in chan-geometry chan-views indicator-parameters plan-controls plan-draft-parity scanner-editor scan-panel stock-watch-presets plan-analysis-parity plan-candidates trade-plans; do
    node "web/test-$name.mjs"
done
npm --prefix web run build
diff -qr web/dist app/static
"${PYTHON:-python}" scripts/check_chan_settings.py --dist web/dist
