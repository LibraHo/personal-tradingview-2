# This NAS already has the moomoo Python SDK in its local OpenD image.
# The default runs charts; the trade Compose overlay runs charts + TLS trading together.
FROM ghcr.io/pyo3/maturin:v1.9.4 AS scan-native
RUN --mount=type=bind,source=native/scan,target=/src/native/scan \
    --mount=type=bind,source=native/indicators,target=/src/native/indicators \
    --mount=type=bind,source=native/history,target=/src/native/history \
    --mount=type=bind,source=native/storage,target=/src/native/storage \
    --mount=type=bind,source=native/settings,target=/src/native/settings \
    CARGO_TARGET_DIR=/tmp/native-target maturin build --manifest-path /src/native/scan/Cargo.toml \
    --release --locked --features pyo3/abi3-py39 --out /wheels

FROM moomoo-opend:local
WORKDIR /srv/market
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
RUN python3 -m pip install --no-cache-dir --index-url https://pypi.tuna.tsinghua.edu.cn/simple \
    fastapi==0.115.12 'uvicorn[standard]==0.34.2' tzdata==2026.1
COPY --from=scan-native /wheels/ /tmp/nasmarket-wheels/
RUN python3 -m pip install --no-cache-dir --no-index /tmp/nasmarket-wheels/*.whl \
    && python3 -c "from nasmarket_scan_native import TradeLog, range_tests, level_tests, wick_pivots, swing_chain, stroke_anchors, ReportArchive, AnalysisRegistry, SymbolDirectory, read_history, write_history, annotate_bars, session_fields, sma, smooth, aggregate_hours, hour_bucket, chart_grid, nine_turn, aroon, setting, RuleTimeline, ScanRules, compare_series, normalize_bar, normalize_snapshots, chip_levels, ticker_rows, option_volumes, extra_indicator, macd, job_checkpoint, save_job_progress, save_job_checkpoint, job_control_state, job_command, job_queue_rows, ScanJobSession, strategy_closed, strategy_signal, StrategyDatabase, plan_slots, plan_reference, plan_series, plan_session, plan_outcome, plan_summary, VwapBatch, vwap_minutes, vwap_daily, capital_flow_points"
ENV NAS_MARKET_RUST_SMA=1 NAS_MARKET_RUST_COMPARE=1
COPY app/ ./app/
EXPOSE 8000 8443
ENTRYPOINT ["python3", "-m", "uvicorn", "app.main:app", "--host", "0.0.0.0", "--port", "8000", "--workers", "1"]
