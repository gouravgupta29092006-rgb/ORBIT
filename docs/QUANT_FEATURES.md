# Quantitative features

The Rust service calculates features from completed spot candles only. Each pair and timeframe is independent. Missing, invalid and provisional candles break the series and restart warm-up. No provisional feature values are persisted.

## Calculation conventions

All arithmetic uses rust_decimal, with a 96-bit decimal mantissa and up to 28 decimal places. Division and square roots round to the library's decimal precision. Inputs outside the supported price range 0.00000001 through 100000000 or volume above 1000000000000 are marked undefined. Overflow and zero denominators in checked statistical calculations yield undefined values.

- EMA uses an SMA seed of n closes, then alpha 2/(n+1).
- RSI uses Wilder smoothing seeded from n price changes. Flat prices yield 50, gains without losses 100.
- ATR uses Wilder smoothing of true range, starting with high minus low. ADX uses n directional movements and n DX values, requiring 2n candles. A flat directional range yields zero.
- MACD uses fast and slow EMAs and an EMA of the MACD line for its signal.
- Bollinger Bands use the rolling mean and population standard deviation. Donchian channels use the rolling high and low and their midpoint.
- VWAP is rolling typical price, (high + low + close)/3, weighted by base volume. Zero volume is undefined.
- ROC is 100 times the n-period fractional price change. Relative volume divides current volume by the mean of the previous n volumes.
- Z-score uses the current close and the population standard deviation of the trailing window. MAD Z-score uses 0.67448975 times the distance from the window median divided by the median absolute deviation around that same median. Zero dispersion is undefined.
- EWMA volatility is the square root of the exponentially weighted squared simple returns, seeded with their n-return mean. It is per candle and is not annualised.

Recursive indicators use at most 1,001 contiguous candles per output, seeded at the start of that trailing window. This finite history makes incremental and full calculations consistent. Earlier history has no influence once it leaves the window.

## Storage and scheduling

Migration 0003 stores versioned feature values, input ranges, source close time, input availability time and calculation time. Completed-candle inserts enqueue 256-candle blocks. Late insertions invalidate dependent blocks. A single worker processes bounded jobs, retries failures independently and hides dirty results until recalculation. Historical market data fetched later has a later availability timestamp.

Candle retention keeps at least 1,002 intervals per timeframe. The default initial market backfill is 500 candles. Existing installations with an explicit lower backfill setting may need to raise it and restart to warm up longer indicators. Daily candles require sufficient provider history.

## API and configuration

GET /api/v1/quant/features and /features/{pair} return all features. /indicators and /indicators/{pair} omit statistical features. /timeframes lists supported intervals and /health reports queue state.

List parameters are pair, timeframe, name, start, end, as_of and limit (1–500). Times are UTC Unix milliseconds. Start and end filter candle close time. As-of filters both close and input availability time. The API reports stale results after three intervals. Calculation timestamps describe processing time.

Set ORBIT_QUANT_PARAMETERS to a complete JSON object matching Parameters in services/core-rust/src/quant/mod.rs to override periods. Periods range from 2 to 200. Changing parameters creates a new definition and schedules a rebuild. The default definition uses the specified milestone periods.
