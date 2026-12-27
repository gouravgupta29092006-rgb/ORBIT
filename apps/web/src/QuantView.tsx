import { useQuery } from '@tanstack/react-query'
import { useSearchParams } from 'react-router-dom'
import { getJson } from './api'

type Feature = {
  pair_id: string; interval: string; name: string; value: string | null
  status: 'complete' | 'insufficient' | 'undefined'; close_ms: number; calculated_ms: number
  available_ms: number; input_count: number; stale: boolean; definition_id: string
}
type Pair = { pair_id: string; provider: string; symbol: string }
const obj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null
const feature = (v: unknown): v is Feature => obj(v) && typeof v.pair_id === 'string'
  && typeof v.interval === 'string' && typeof v.name === 'string'
  && (v.value === null || typeof v.value === 'string')
  && ['complete','insufficient','undefined'].includes(String(v.status))
  && ['close_ms','calculated_ms','available_ms','input_count'].every(k => Number.isSafeInteger(v[k]))
  && typeof v.stale === 'boolean' && typeof v.definition_id === 'string'
const pair = (v: unknown): v is Pair => obj(v) && typeof v.pair_id === 'string'
  && typeof v.provider === 'string' && typeof v.symbol === 'string'
const list = <T,>(guard: (v: unknown) => v is T) => (v: unknown): v is { data: T[] } =>
  obj(v) && Array.isArray(v.data) && v.data.every(guard)
const timeframes = ['1m','5m','15m','1h','4h','1d']
const label = (name: string) => name.replace(/^ema_(\d+)$/, 'EMA $1')
  .replace(/^rsi_(\d+)$/, 'RSI $1').replace(/^adx_(\d+)$/, 'ADX $1').replace(/^atr_(\d+)$/, 'ATR $1')
  .replace('bb_', 'Bollinger ').replace('donchian_', 'Donchian ')
  .replace('macd_signal', 'MACD signal').replace('macd_histogram', 'MACD histogram')
  .replace('macd', 'MACD').replace('vwap', 'VWAP').replace('mad_zscore', 'MAD Z-score')
  .replace('zscore', 'Z-score').replace('relative_volume', 'Relative volume')
  .replace('ewma_volatility', 'EWMA volatility').replace('rolling_mean', 'Rolling mean')
  .replace('rolling_stddev', 'Rolling standard deviation').replace('roc', 'ROC')
const stamp = (n: number) => new Date(n).toLocaleString()

export function QuantView() {
  const [params, setParams] = useSearchParams()
  const selected = params.get('pair') ?? ''
  const tf = timeframes.includes(params.get('timeframe') ?? '') ? params.get('timeframe')! : '1h'
  const pairs = useQuery({ queryKey: ['quant-pairs'], queryFn: ({ signal }) =>
    getJson('/api/v1/markets/tickers?limit=200', list(pair), signal), refetchInterval: 60000 })
  const current = selected || pairs.data?.data.find(p => p.provider !== 'solana')?.pair_id || ''
  const features = useQuery({ queryKey: ['quant-features', current, tf], enabled: !!current,
    queryFn: ({ signal }) => getJson('/api/v1/quant/features/' + encodeURIComponent(current)
      + '?timeframe=' + tf + '&limit=200', list(feature), signal), refetchInterval: 30000 })
  const choices = (pairs.data?.data ?? []).filter(p => p.provider !== 'solana')
  const rows = features.data?.data ?? []
  const latest = rows.reduce((n, f) => Math.max(n, f.close_ms), 0)
  const update = (key: string, value: string) => { const next = new URLSearchParams(params); next.set(key, value); setParams(next) }
  return <>
    <div className="eyebrow"><span className="line" /> QUANTITATIVE DATA</div>
    <h1>Quantitative Intelligence</h1><p className="subtitle">Completed-candle indicators and statistical features.</p>
    <section className="panel market-panel">
      <div className="market-filters">
        <label>Market pair <select value={current} onChange={e => update('pair', e.target.value)}>
          {!current && <option value="">No spot pairs</option>}
          {current && !choices.some(p => p.pair_id === current) && <option value={current}>{current}</option>}
          {choices.map(p => <option key={p.pair_id} value={p.pair_id}>{p.provider} {p.symbol}</option>)}
        </select></label>
        <label>Timeframe <select value={tf} onChange={e => update('timeframe', e.target.value)}>
          {timeframes.map(t => <option key={t}>{t}</option>)}
        </select></label>
      </div>
      {pairs.isError && <p role="status">Market pairs unavailable.</p>}
      {!current ? <p>{pairs.isPending ? 'Loading pairs…' : 'No spot observations available.'}</p>
        : features.isPending ? <p>Loading features…</p> : features.isError ? <p role="status">Quantitative data unavailable.</p>
        : !rows.length ? <p>No calculated features available. Check ingestion and calculation progress.</p> : <>
          <p>Source candle closed {stamp(latest)} {rows[0].stale && ' · stale'}</p>
          <p className="subtitle">Completed candles only · {rows[0].definition_id}</p>
          <div className="table-wrap"><table><thead><tr><th>Feature</th><th>Value</th><th>Status</th><th>Calculated</th></tr></thead>
            <tbody>{rows.filter(f => f.close_ms === latest).map(f => <tr key={f.name}>
              <td>{label(f.name)}</td><td>{f.value ?? '—'}</td><td>{f.status}</td><td>{stamp(f.calculated_ms)}</td>
            </tr>)}</tbody></table></div>
        </>}
    </section>
  </>
}
