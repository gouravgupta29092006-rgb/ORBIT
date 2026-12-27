# Market data ingestion

Workers discover metadata on initial connection and refresh it every 15 minutes. Bybit follows cursors through all spot pages before replacing the in-memory metadata. A failed page leaves the previous metadata intact. Spot workers fetch tickers, configured candle intervals, book snapshots and recent trades for configured active pairs. Initial candle backfill pages backward with an upper bound of 5,000 rows per interval. Later polls request the latest two candles.

Candle close times are exclusive UTC boundaries. Open times must align with the interval. A candle is complete only when its close boundary is at or before the provider snapshot time. Binance server time is captured before each interval request and Bybit uses the kline response time. Snapshot times must be within five minutes of receipt. Historical values from an incomplete candle never become completed solely through local clock passage.

Writes are transactional. Incomplete candles can advance only with a newer source snapshot and receipt time. Completed candles are immutable. A conflicting completed observation is recorded as a completed_candle_conflict quality event and the stored value is retained. An operator must investigate corrections before any manual repair. Duplicate observations do not rewrite completed records.

Ticker updates require newer receipt and, when available, newer source time. Book updates require newer receipt and source time when available; source-less snapshots cannot regress a known numeric sequence. Retention removes old trades and quality events during ingestion. Candle retention also preserves at least 1,002 intervals per timeframe for quantitative features. HTTP timeouts, bounded retries, pacing and worker backoff limit reconnect traffic. Shutdown cancels active provider collection.

Polling can miss trades between snapshots. Books are not a sequenced order-book reconstruction. The source does not guarantee complete historical coverage.
