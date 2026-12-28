# This NAS already has the moomoo Python SDK in its local OpenD image.
# The default runs charts; the trade Compose overlay runs charts + TLS trading together.
FROM node:22-alpine AS web
WORKDIR /web
COPY web/package*.json ./
RUN npm ci
COPY web/ ./
COPY app/indicator_inputs.json app/tdx_formulas.json /app/
RUN npm run build

FROM ghcr.io/pyo3/maturin:v1.9.4 AS scan-native
# The portable TLS build runs OpenSSL's Perl Configure, including IPC::Cmd.
RUN yum install -y perl-core && yum clean all
RUN --mount=type=bind,source=native/scan,target=/src/native/scan \
    --mount=type=bind,source=native/chan,target=/src/native/chan \
    --mount=type=bind,source=native/trading,target=/src/native/trading \
    --mount=type=bind,source=native/opend,target=/src/native/opend \
    --mount=type=bind,source=native/indicators,target=/src/native/indicators \
    --mount=type=bind,source=native/history,target=/src/native/history \
    --mount=type=bind,source=native/storage,target=/src/native/storage \
    --mount=type=bind,source=native/settings,target=/src/native/settings \
    CARGO_TARGET_DIR=/tmp/native-target maturin build --manifest-path /src/native/scan/Cargo.toml \
    --release --locked --features pyo3/abi3-py39 --out /wheels
RUN --mount=type=bind,source=native/history,target=/src/native/history \
    --mount=type=bind,source=native/indicators,target=/src/native/indicators \
    --mount=type=bind,source=native/launcher,target=/src/native/launcher \
    --mount=type=bind,source=app/scan_catalog.json,target=/src/app/scan_catalog.json \
    --mount=type=bind,source=app/tdx_formulas.json,target=/src/app/tdx_formulas.json \
    --mount=type=bind,source=app/notification_schema.sql,target=/src/app/notification_schema.sql \
    --mount=type=bind,source=native/storage,target=/src/native/storage \
    --mount=type=bind,source=native/settings,target=/src/native/settings \
    --mount=type=bind,source=native/trading,target=/src/native/trading \
    CARGO_TARGET_DIR=/tmp/launcher-target cargo build --manifest-path /src/native/launcher/Cargo.toml --release --locked

RUN --mount=type=bind,source=native/news,target=/src/native/news \
    PYO3_NO_PYTHON=1 CARGO_TARGET_DIR=/tmp/news-target cargo build --manifest-path /src/native/news/Cargo.toml --release --locked

FROM moomoo-opend:local
WORKDIR /srv/market
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
RUN python3 -m pip install --no-cache-dir --index-url https://pypi.tuna.tsinghua.edu.cn/simple \
    fastapi==0.115.12 granian==2.8.10 websockets==15.0.1 tzdata==2026.1
COPY --from=scan-native /tmp/launcher-target/release/nas-market-run /usr/local/bin/
COPY --from=scan-native /wheels/ /tmp/nasmarket-wheels/
RUN python3 -m pip install --no-cache-dir --no-index /tmp/nasmarket-wheels/*.whl \
    && python3 -c "from nasmarket_scan_native import trade_preview, trade_capacity, trading_owner, OperatorCredentials, notification_collect, notification_deliver, notification_recover, opend_snapshot_request, opend_quote_frame, opend_snapshot_page, opend_snapshot_cache, ScanBatch, monitor_windows, monitor_slot, monitor_fixed, stock_screen_request, stock_screen_page, StockScreenCache, opend_kline, opend_subscribe, opend_release, price_patterns, depth_levels, depth_subscribe, depth_idle, depth_ticks, depth_snapshot, drawing_workspace, TradingSessions, rsi, directional, bollinger, ledger_book, ledger_detail, review_save_entry, review_save_rule, review_days, review_rules, review_dashboard, review_mentions, opening_times, opening_bar, TradeLog, range_tests, level_tests, wick_pivots, swing_chain, stroke_anchors, ReportArchive, AnalysisRegistry, SymbolDirectory, read_history, write_history, annotate_bars, session_fields, sma, smooth, aggregate_hours, hour_bucket, chart_grid, nine_turn, aroon, setting, RuleTimeline, ScanRules, compare_series, normalize_bar, normalize_snapshots, chip_levels, ticker_rows, option_volumes, extra_indicator, macd, job_checkpoint, save_job_progress, save_job_checkpoint, job_control_state, job_command, job_queue_rows, ScanJobSession, strategy_closed, strategy_signal, StrategyDatabase, plan_slots, plan_reference, plan_series, plan_session, plan_outcome, plan_summary, VwapBatch, vwap_minutes, vwap_daily, capital_flow_points"
ENV NAS_MARKET_RUST_SMA=1 NAS_MARKET_RUST_COMPARE=1
COPY --from=scan-native /tmp/news-target/release/libnasmarket_news.so ./nasmarket_news.abi3.so
COPY app/ ./app/
COPY --from=web /web/dist ./app/static/
RUN --mount=type=bind,source=scripts/precompress_assets.py,target=/tmp/precompress_assets.py python3 /tmp/precompress_assets.py
EXPOSE 8000 8443
ENTRYPOINT ["nas-market-run","chart"]
