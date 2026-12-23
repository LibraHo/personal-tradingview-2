# Canonical reads: phase 4 candidate

The four read-only entrances now have opt-in Rust launcher dispatch. This is not
a removal of ASGI, a new API, a deployment, or a proof of lower latency. They
reuse the exact existing callbacks (the business rules behind them are already
native after phases 1–2).

| Existing HTTP route | Native private frame | Socket / response |
|---|---|---|
| GET /api/radar/liquidity | radar / heatmap, market, liquidity, empty page | scanner.sock; no new cache header or cache use |
| GET /api/market-analysis/structure | structure, original eight inputs | chart.analysis.sock; no-store on 200 |
| GET /api/trade/market-analysis/structure | structure, original eight inputs | trade.analysis.sock; existing TLS secure headers |
| GET /api/v1/chan | chan, original six inputs (strict policy in original callback) | scanner.sock; read bearer scope, private, no-store on 200 |

The original ASGI registrations, OpenAPI schema and gateway allowlists are
unchanged. The public agent route still requires its existing bearer after
gateway forwarding; the TLS native agent allowlist has **not** been expanded.
The mixed /api/market/radar/liquidity path has not been introduced. No mutation,
control, job enqueue semantics or retry policies have been altered.

## Safety and fallback

- Default behaviour is unchanged. Only a launcher process with environment
  `NAS_MARKET_CANONICAL_READS=1` attempts the new route. Enable for an isolated
  candidate first, not the active NAS service. No global configuration or
  Docker deployment manifest was changed.
- Canonical means exact path, GET, known zero-length body, no upgrade or
  transfer encoding, no duplicate sensitive headers. Raw query names must be
  unique and recognized and values must be nonempty simple ASCII. Unusual
  percent-encoding, plus signs, trailing slashes, unknown extra fields,
  duplicated parameters, invalid values, unsupported symbols/sessions and
  noncanonical bearer/query envelopes remain with the original compatibility
  handler before exchange. This preserves original FastAPI coercion and error
  ordering rather than inventing a second validator.
- Auth stays in the existing chart admission/TLS admission and scanner token
  check. Missing/invalid bearer results in 401 plus WWW-Authenticate: Bearer,
  insufficient grant in 403. No new trust header, public permission or
  management scope. Existing legacy DB token shapes still delegate.
- Liquidity is deliberately not routed via the special flow pages that can
  start fetching an archive. Normal liquidity reads share the original radar,
  scheduler, provider gates and archive database. No independent cache added.
- After any private exchange is attempted, return the response or existing
  internal error. Never retry using ASGI: a read may invoke a provider/cache
  operation even though it is not a trading mutation.
- The worker frame carries status + bytes, not arbitrary headers. Reproduce
  these canonical success headers and original known HTTP errors. Arbitrary
  worker crashes or transport loss may still return the launcher's 500 rather
  than the ASGI proxy's 502 or generic 500, and TLS upstream error propagation
  is not proven here. Full wire parity remains a release gate.

## Optional route audit

Set `NAS_MARKET_ROUTE_AUDIT=1` only in a test candidate. Fixed 4×7 atomic counters
classify actual completed branches: existing compatibility forwarding with
switch off/on, rejected admission/token, returned worker 2xx / 4xx / other, or
exchange error. A cumulative snapshot is emitted to the process log after
every 256 observations, static labels and counts only. No URL/query, symbol,
token, headers, user/account identifiers, IP, exception text or dynamic route
labels are logged. This is **not** a full 247-route instrument, latency study,
or a unique-request counter: gateway and chart hops may each be observed.
Abandoned requests/other early branches are not counted. The compatibility
classification is coarse, not a guessed parser failure reason. No new route,
endpoint, file, database, network destination, or public stats API is added.

## Verification and acceptance

Local verification on Rust 1.88.0: release PyO3 extension SHA256
07809892b094b11d1c6e4b142a7b70be9668329e321ea4ecf9e915b55f37b4b5.
184 offline Python analysis/Chan/industry/scan/notification tests, plus
25 separately run fake-broker TLS tests, passed. The TLS group intentionally
uses its mocked default upstream URL; the other group uses a closed loopback
address for unavailable historical bars. All three new launcher tests passed
with switch off and on; the existing scanner worker and analysis invalid-body
socketless regressions passed. The debug launcher and release scan extension
compiled. Node geometry passed.

- Run the launcher socketless canonical tests with both switch values; check
  header shaping, scoped authorization, cache bypass, frame order, rejected
  duplicates and fallback. Run the pre-existing scanner worker regression
  and invalid analysis body preservation test.
- Run tests/test_canonical_read_workers.py against the **new release extension**
  to compare actual route bodies with the worker frame body for chart and TLS
  structure, strict v1/chan, overlay/context/six combinations, 409 conflicts,
  and success cache headers. Existing test_industry_native.py additionally
  compares dedicated liquidity HTTP, heatmap, and private market worker.
- Regression includes existing analysis, Chan, industry/liquidity, scan API,
  notification and fake-broker TLS tests, and node web/test-chan-geometry.mjs.
  The historical route inventory remains exactly 247 with SHA256
  c6717fa3c7c3a81f6ed2fa6e3f2ca42365e35cfe00b14517e1f03c668326decd.
- The unchanged baseline market_forward::tests::
  canonical_agent_gateway_matches_the_frozen_service_inventory fails for
  GET /api/v1/chan (native TLS forwarding allowlist). This candidate preserves
  the existing TLS ASGI forwarder; it does not silently expand the allowlist
  to make that test pass.
- Cloud sandbox does not permit the real Unix-socket chain, so do not infer
  end-to-end listener parity from socketless worker tests. No socket bypass
  or live provider/trading activity was performed. Before any production
  use, build an isolated candidate image, check image ID and loaded extension,
  start both old/default-off and opt-in candidates with identical frozen
  fixtures, and test actual LAN/chart and HTTPS/trade and scoped agent ingress
  through the real private sockets. Compare status, exact JSON body/cache and
  security headers (including missing, invalid, read-less and revoked bearer
  grants), valid/invalid/encoded/duplicate/unknown query combinations, provider
  error, unavailable worker, and verify no double dispatch or archive fetch.
  Confirm default-off is unchanged. Require node geometry and repository
  review_features.py --check-chan-image against the authorized candidate.
  Keep the ASGI fallback and active NAS unchanged until all release gates
  pass and Alex approves switching. A failure means use default-off, fix and
  retest, not reissue an attempted exchange.
