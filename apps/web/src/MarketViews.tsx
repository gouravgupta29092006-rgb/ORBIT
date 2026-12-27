import { useQuery } from '@tanstack/react-query'
import { Link, useParams } from 'react-router-dom'
import { useState } from 'react'
import { getJson } from './api'

type RecordValue = Record<string, unknown>
type Page<T> = { data: T[]; limit: number; offset: number; next_offset: number | null }
type Health = { provider: string; status: string; last_success_ms: number | null; last_error: string | null; stale: boolean
  network_status?: string; ingestion_status?: string; quality_status?: string; freshness_status?: string }
type Ticker = {
  pair_id: string; last: string; price_unit: string; volume_24h: string | null; volume_unit: string | null
  change_24h_fraction: string | null; source_ms: number | null; received_ms: number; estimated: boolean
  provider: string; base_symbol: string; quote_symbol: string; stale: boolean
}
type Pair = { id: string; symbol: string; provider: string; base_id: string; quote_id: string; status: string; market_type: string }
type Candle = { open_ms: number; open: string; high: string; low: string; close: string; volume: string; complete: boolean }
type Quality = { provider: string; code: string; reference: string | null; received_ms: number }
const record = (v: unknown): v is RecordValue => typeof v === 'object' && v !== null
const nullableString = (v: unknown) => v === null || typeof v === 'string'
const nullableTime = (v: unknown) => v === null || (typeof v === 'number' && Number.isSafeInteger(v))
const health = (v: unknown): v is Health => record(v) && typeof v.provider === 'string'
  && typeof v.status === 'string' && nullableTime(v.last_success_ms) && nullableString(v.last_error) && typeof v.stale === 'boolean'
  && ['network_status', 'ingestion_status', 'quality_status', 'freshness_status'].every(k => v[k] === undefined || typeof v[k] === 'string')
const ticker = (v: unknown): v is Ticker => record(v) && typeof v.pair_id === 'string'
  && typeof v.last === 'string' && typeof v.price_unit === 'string' && nullableString(v.volume_24h)
  && nullableString(v.volume_unit) && nullableString(v.change_24h_fraction) && nullableTime(v.source_ms)
  && typeof v.received_ms === 'number' && typeof v.estimated === 'boolean'
  && typeof v.provider === 'string' && typeof v.base_symbol === 'string'
  && typeof v.quote_symbol === 'string' && typeof v.stale === 'boolean'
const pair = (v: unknown): v is Pair => record(v) && ['id','symbol','provider','base_id','quote_id','status','market_type'].every(k => typeof v[k] === 'string')
const candle = (v: unknown): v is Candle => record(v) && typeof v.open_ms === 'number'
  && ['open','high','low','close','volume'].every(k => typeof v[k] === 'string') && typeof v.complete === 'boolean'
const quality = (v: unknown): v is Quality => record(v) && typeof v.provider === 'string'
  && typeof v.code === 'string' && nullableString(v.reference) && typeof v.received_ms === 'number'
function pageOf<T>(guard: (v: unknown) => v is T) {
  return (v: unknown): v is Page<T> => record(v) && Array.isArray(v.data) && v.data.every(guard)
    && typeof v.limit === 'number' && typeof v.offset === 'number' && nullableTime(v.next_offset)
}
const healthPage = pageOf(health)
const tickerPage = pageOf(ticker)
const candlePage = pageOf(candle)
const qualityPage = pageOf(quality)
const pairDetail = (v: unknown): v is { data: Pair } => record(v) && pair(v.data)
const stamp = (ms: number | null) => ms === null ? 'Source time unavailable' : new Date(ms).toLocaleString()
const change = (fraction: string | null) => fraction === null || !Number.isFinite(Number(fraction))
  ? '—' : `${(Number(fraction) * 100).toFixed(2)}%`

export function ProviderHealth() {
  const query = useQuery({
    queryKey: ['market-health'],
    queryFn: ({ signal }) => getJson('/api/v1/markets/providers/health', healthPage, signal),
    refetchInterval: 30000,
  })
  return <section className="panel market-panel">
    <div className="panel-title"><h2>Market providers</h2></div>
    {query.isPending ? <p>Loading provider health…</p> : query.isError ? <p role="status">Provider health unavailable.</p>
      : !query.data.data.length ? <p>No providers registered.</p> : query.data.data.map(p =>
        <div className="provider-row" key={p.provider}>
          <strong>{p.provider}</strong><span className="badge">{p.status}{p.stale ? ' · stale' : ''}</span>
          <small>{p.last_success_ms === null ? 'No successful update' : stamp(p.last_success_ms)}</small>
          {p.network_status && <small>Network {p.network_status} · Ingestion {p.ingestion_status} · Quality {p.quality_status} · Freshness {p.freshness_status}</small>}
          {p.provider === 'solana' && <small>DEX Screener estimates · unverified</small>}
          {p.last_error && <small role="status">{p.last_error}</small>}
        </div>)}
  </section>
}

function QualityEvents() {
  const query = useQuery({ queryKey: ['market-quality'], queryFn: ({ signal }) =>
    getJson('/api/v1/markets/data-quality?limit=10', qualityPage, signal), refetchInterval: 30000 })
  return <section className="panel market-panel"><h2>Recent data quality events</h2>
    {query.isPending ? <p>Loading quality events…</p> : query.isError ? <p role="status">Quality events unavailable.</p>
      : !query.data.data.length ? <p>No quality events recorded.</p> : query.data.data.map((q, i) =>
        <div className="provider-row" key={`${q.received_ms}:${i}`}>
          <strong>{q.provider}</strong><span>{q.code}</span><small>{stamp(q.received_ms)}</small>
          {q.reference && <small>{q.reference}</small>}
        </div>)}
  </section>
}

export function MarketScanner() {
  const [search, setSearch] = useState('')
  const [provider, setProvider] = useState('')
  const [offset, setOffset] = useState(0)
  const params = new URLSearchParams({ limit: '50', offset: String(offset) })
  if (search.trim()) params.set('search', search.trim())
  if (provider) params.set('provider', provider)
  const query = useQuery({
    queryKey: ['market-tickers', search, provider, offset],
    queryFn: ({ signal }) => getJson(`/api/v1/markets/tickers?${params}`, tickerPage, signal),
    refetchInterval: 30000,
  })
  return <>
    <div className="eyebrow"><span className="line" /> MARKET DATA</div>
    <h1>Market Scanner</h1><p className="subtitle">Discover observed spot pairs and Solana pools.</p>
    <div className="panel-grid"><ProviderHealth /></div>
    <section className="panel market-panel">
      <div className="panel-title"><h2>Latest observations</h2></div>
      <div className="market-filters">
        <label>Asset or pair <input value={search} maxLength={64} onChange={e => { setSearch(e.target.value); setOffset(0) }} /></label>
        <label>Provider <select value={provider} onChange={e => { setProvider(e.target.value); setOffset(0) }}>
          <option value="">All providers</option><option value="binance">Binance</option>
          <option value="bybit">Bybit</option><option value="solana">Solana</option>
        </select></label>
      </div>
      {query.isPending ? <p>Loading market observations…</p> : query.isError ? <p role="status">Market data unavailable. Check the core service.</p>
        : !query.data.data.length ? <p>No matching observations. Check provider health or adjust the filters.</p>
        : <div className="table-wrap"><table><thead><tr><th>Pair</th><th>Price</th><th>24h change</th><th>24h volume</th><th>Updated</th></tr></thead>
          <tbody>{query.data.data.map(t => <tr key={t.pair_id}>
            <td><Link to={`/markets/${encodeURIComponent(t.pair_id)}`}>{t.base_symbol}/{t.quote_symbol}</Link>
              <small>{t.provider}{t.estimated ? ' · estimated' : ''}{t.stale ? ' · stale' : ''}</small></td>
            <td>{t.last} {t.price_unit === 'USD' ? 'USD' : '(quote)'}</td><td>{change(t.change_24h_fraction)}</td>
            <td>{t.volume_24h ?? '—'} {t.volume_unit ?? ''}</td>
            <td>{stamp(t.source_ms ?? t.received_ms)}{t.source_ms === null && <small>Received locally</small>}</td>
          </tr>)}</tbody></table></div>}
      <div className="market-actions">
        <button disabled={!offset} onClick={() => setOffset(Math.max(0, offset - 50))}>Previous</button>
        <button disabled={query.data?.next_offset == null} onClick={() => setOffset(query.data?.next_offset ?? offset)}>Next</button>
      </div>
    </section>
    <QualityEvents />
  </>
}

export function MarketDetail() {
  const { pairId = '' } = useParams()
  const [interval, setInterval] = useState('1h')
  const encoded = encodeURIComponent(pairId)
  const details = useQuery({ queryKey: ['market-pair', pairId], queryFn: ({ signal }) =>
    getJson(`/api/v1/markets/pairs/${encoded}`, pairDetail, signal) })
  const prices = useQuery({ queryKey: ['market-price', pairId], queryFn: ({ signal }) =>
    getJson(`/api/v1/markets/tickers?pair=${encoded}`, tickerPage, signal), refetchInterval: 30000 })
  const candles = useQuery({
    queryKey: ['market-candles', pairId, interval],
    queryFn: ({ signal }) => getJson(`/api/v1/markets/candles?pair=${encoded}&interval=${interval}&limit=50`, candlePage, signal),
    enabled: details.data?.data.market_type === 'spot',
  })
  return <>
    <div className="eyebrow"><Link to="/markets">MARKET SCANNER</Link></div>
    <h1>{details.data?.data.symbol ?? 'Pair details'}</h1>
    <section className="panel market-panel">
      {details.isPending ? <p>Loading pair…</p> : details.isError ? <p role="status">Pair unavailable.</p> : <>
        <h2>Source and metadata</h2><p>{details.data.data.provider} · {details.data.data.status}</p>
        <p>{details.data.data.base_id} / {details.data.data.quote_id}</p>
      </>}
      {prices.isPending ? <p>Loading price…</p> : prices.isError ? <p>Price unavailable.</p>
        : prices.data.data.length ? <p>Latest price {prices.data.data[0].last} {prices.data.data[0].price_unit} · {stamp(prices.data.data[0].source_ms ?? prices.data.data[0].received_ms)}
          {prices.data.data[0].estimated && <small>Third-party estimate · unverified</small>}</p>
        : <p>No price observation.</p>}
    </section>
    <section className="panel market-panel">
      <div className="panel-title"><h2>Candle history</h2>
        {details.data?.data.market_type === 'spot' && <select aria-label="Candle interval" value={interval} onChange={e => setInterval(e.target.value)}>
          {['1m','5m','15m','1h','4h','1d'].map(i => <option key={i}>{i}</option>)}
        </select>}
      </div>
      {details.data?.data.market_type === 'dex' ? <p>Candles are unavailable for this source.</p>
        : candles.isPending ? <p>Loading candles…</p> : candles.isError ? <p>Candle history unavailable.</p>
        : !candles.data?.data.length ? <p>No candles stored.</p> : <div className="table-wrap"><table>
          <thead><tr><th>Open time</th><th>Open</th><th>High</th><th>Low</th><th>Close</th><th>Volume</th><th>Status</th></tr></thead>
          <tbody>{candles.data.data.map(c => <tr key={c.open_ms}><td>{stamp(c.open_ms)}</td><td>{c.open}</td>
            <td>{c.high}</td><td>{c.low}</td><td>{c.close}</td><td>{c.volume}</td><td>{c.complete ? 'Closed' : 'Open'}</td></tr>)}</tbody>
        </table></div>}
    </section>
  </>
}
