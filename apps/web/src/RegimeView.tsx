import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { getJson } from './api'
type Obj = Record<string, unknown>
const obj = (v: unknown): v is Obj => typeof v === 'object' && v !== null
const page = (v: unknown): v is { data: Obj[] } => obj(v) && Array.isArray(v.data) && v.data.every(obj)
const times = ['1m','5m','15m','1h','4h','1d']
export function RegimeView() {
  const [pair,setPair]=useState('binance:BTCUSDT')
  const [tf,setTf]=useState('1h')
  const base='/api/v1/regimes/'+encodeURIComponent(pair)
  const current=useQuery({queryKey:['regime',pair,tf],queryFn:({signal})=>
    getJson(base+'?timeframe='+tf+'&limit=1',page,signal),refetchInterval:30000})
  const transitions=useQuery({queryKey:['regime-transitions',pair,tf],queryFn:({signal})=>
    getJson(base+'/transitions?timeframe='+tf+'&limit=10',page,signal),refetchInterval:30000})
  const summary=useQuery({queryKey:['regime-summary',pair],queryFn:({signal})=>
    getJson(base+'/summary',(v):v is Obj=>obj(v)&&typeof v.trend_alignment==='string',signal),refetchInterval:30000})
  const row=current.data?.data[0]
  const dims=row && obj(row.dimensions) ? row.dimensions : {}
  return <>
    <div className="eyebrow"><span className="line"/> MARKET CONDITIONS</div>
    <h1>Market Regimes</h1><p className="subtitle">Descriptive evidence from completed candles.</p>
    <section className="panel market-panel"><div className="market-filters">
      <label>Pair ID <input value={pair} onChange={e=>setPair(e.target.value)} /></label>
      <label>Timeframe <select value={tf} onChange={e=>setTf(e.target.value)}>{times.map(t=><option key={t}>{t}</option>)}</select></label>
    </div>
    {current.isPending?<p>Loading regimes…</p>:current.isError?<p>Regimes unavailable.</p>:!row?<p>No classification available.</p>:<>
      <p>Quality {String(row.quality)} · {row.stale?'Stale':'Current'} · Closed {new Date(Number(row.close_ms)).toLocaleString()}</p>
      {Object.entries(dims).map(([key,v])=>obj(v)&&<div className="provider-row" key={key}>
        <strong>{key}</strong><span>{String(v.label).replaceAll('_',' ')}</span>
        <small>Evidence {String(v.score)}% · {String(v.explanation)}</small>
        {Array.isArray(v.supporting)&&<small>{v.supporting.join(', ')}</small>}
      </div>)}
      <details><summary>Supporting indicators</summary>{obj(row.indicators)&&Object.entries(row.indicators).map(([k,v])=><p key={k}>{k}: {String(v)}</p>)}</details>
    </>}</section>
    <section className="panel market-panel"><h2>Multi-timeframe alignment</h2>
      {summary.isError?<p>Summary unavailable.</p>:summary.data?<>
        <p>Trend alignment · {String(summary.data.trend_alignment)}</p>
        <p>Volatility disagreement · {summary.data.volatility_disagreement == null ? 'Insufficient data' : summary.data.volatility_disagreement ? 'Yes' : 'No'}</p>
        {(['short_term','long_term'] as const).map(group=><div key={group}>
          <h3>{group==='short_term'?'Short term':'Long term'}</h3>
          {Array.isArray(summary.data[group]) && summary.data[group].filter(obj).map((v,i)=><p key={i}>{String(v.timeframe)} · {String(v.trend)}</p>)}
        </div>)}
        {Array.isArray(summary.data.excluded_timeframes) && summary.data.excluded_timeframes.length>0 &&
          <p>Excluded for quality or freshness · {summary.data.excluded_timeframes.join(', ')}</p>}
      </>:<p>Loading summary…</p>}
    </section>
    <section className="panel market-panel"><h2>Recent transitions</h2>
      {transitions.isError?<p>Transitions unavailable.</p>:transitions.data?.data.length?
        transitions.data.data.map((v,i)=><p key={i}>{String(v.dimension)} · {String(v.from)} → {String(v.to)} · {new Date(Number(v.close_ms)).toLocaleString()}</p>)
        :<p>No transitions available.</p>}
    </section>
  </>
}
