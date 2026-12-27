import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useParams } from 'react-router-dom'
import { getJson } from './api'

type Obj = Record<string, unknown>
const obj = (v: unknown): v is Obj => typeof v === 'object' && v !== null
const page = (v: unknown): v is { data: Obj[] } => obj(v) && Array.isArray(v.data) && v.data.every(obj)
const title = (v: unknown) => String(v ?? 'Unavailable').replaceAll('_', ' ')
const list = (v: unknown) => Array.isArray(v) ? v.map(title).join(', ') : 'Unavailable'
const fields = (v: unknown) => obj(v) ? Object.entries(v).map(([k, x]) => <div className="status-row" key={k}><span>{title(k)}</span><strong>{title(x)}</strong></div>) : <p>Unavailable</p>
export function OpportunityView() {
  const [category,setCategory]=useState('')
  const [direction,setDirection]=useState('')
  const [tf,setTf]=useState('')
  const [status,setStatus]=useState('ranked')
  const query=new URLSearchParams()
  if(category) query.set('category',category)
  if(direction) query.set('direction',direction)
  if(tf) query.set('timeframe',tf)
  if(status!=='ranked') query.set('status',status)
  query.set('limit','100')
  const ranks=useQuery({queryKey:['opportunities',query.toString()],queryFn:({signal})=>
    getJson('/api/v1/opportunities'+(status==='ranked'?'/rankings':'')+'?'+query.toString(),page,signal),refetchInterval:30000})
  const health=useQuery({queryKey:['opportunity-health'],queryFn:({signal})=>
    getJson('/api/v1/opportunities/scanner/health',obj,signal),refetchInterval:30000})
  return <>
    <div className="eyebrow"><span className="line"/> RESEARCH</div>
    <h1>Opportunity Intelligence</h1>
    <p className="subtitle">Preliminary evidence rankings for research. Scores do not authorize trades.</p>
    <section className="panel market-panel"><h2>Scanner health</h2>
      {health.isError?<p>Scanner unavailable.</p>:health.data?<p>{title(health.data.status)} · {String(health.data.scanned)} / {String(health.data.total)} scanned · {String(health.data.cycles)} cycles</p>:<p>Loading scanner…</p>}
      {health.data&&<p>Markets without regime features · {String(health.data.without_features??'Unavailable')}</p>}
      <p>Expected value unavailable. Outcomes have not been calibrated.</p>
    </section>
    <section className="panel market-panel"><h2>Ranked candidates</h2>
      <div className="market-filters">
        <label>Category <select value={category} onChange={e=>setCategory(e.target.value)}><option value="">All</option>{['trend','momentum','breakout','mean_reversion','volatility'].map(v=><option key={v} value={v}>{title(v)}</option>)}</select></label>
        <label>Direction <select value={direction} onChange={e=>setDirection(e.target.value)}><option value="">All</option>{['bullish','bearish','observational'].map(v=><option key={v}>{v}</option>)}</select></label>
        <label>Timeframe <select value={tf} onChange={e=>setTf(e.target.value)}><option value="">All</option>{['1m','5m','15m','1h','4h','1d'].map(v=><option key={v}>{v}</option>)}</select></label>
        <label>Lifecycle <select value={status} onChange={e=>setStatus(e.target.value)}>{['ranked','qualifying','rejected','expired','invalidated','superseded'].map(v=><option key={v}>{v}</option>)}</select></label>
      </div>
      {ranks.isPending?<p>Loading candidates…</p>:ranks.isError?<p>Rankings unavailable.</p>:!ranks.data.data.length?<p>No qualifying candidates.</p>:ranks.data.data.map(o=>
        <article className="provider-row" key={String(o.id)}>
          <Link to={'/opportunities/'+encodeURIComponent(String(o.id))}>{String(o.pair)}</Link>
          <span>{title(o.category)} · {title(o.direction)} · {String(o.timeframe)}</span>
          <strong>Preliminary {obj(o.score)?String(o.score.preliminary):'—'} / 100</strong>
          <small>{title(o.stage)} · {title(o.status)} · {list(o.higher_timeframes)}</small>
          <small>Trend {obj(o.regime)&&obj(o.regime.trend)?title(o.regime.trend.label):'Unavailable'} · Evidence {obj(o.score)?String(o.score.evidence_strength):'—'}</small>
          <small>Higher-timeframe alignment {obj(o.score)&&obj(o.score.components)?String(o.score.components.alignment):'—'} / 100</small>
          <small>Feasibility {obj(o.feasibility)&&o.feasibility.depth_sufficient?'depth observed':'unavailable'} · {obj(o.score)?list(o.score.uncertainty):'Uncertainty unavailable'}</small>
          <small>Estimated round-trip cost {obj(o.feasibility)&&o.feasibility.round_trip_bps!=null?String(o.feasibility.round_trip_bps)+' bps':'Unavailable'}</small>
        </article>)}
    </section>
  </>
}
export function OpportunityDetail() {
  const {id}=useParams()
  const base='/api/v1/opportunities/'+encodeURIComponent(id??'')
  const detail=useQuery({queryKey:['opportunity-detail',id],queryFn:({signal})=>getJson(base,obj,signal)})
  const history=useQuery({queryKey:['opportunity-history',id],queryFn:({signal})=>getJson(base+'/history?limit=50',obj,signal)})
  const o=detail.data
  return <>
    <Link to="/opportunities">Back to candidates</Link>
    <h1>Opportunity detail</h1>
    {detail.isPending?<p>Loading opportunity…</p>:detail.isError?<p>Opportunity unavailable.</p>:o&&<>
      <section className="panel market-panel"><h2>{String(o.pair)}</h2>
        <p>{title(o.category)} · {title(o.direction)} · {title(o.stage)} · {title(o.status)}</p>
        <p>Reference price {String(o.reference_price)} · Source {new Date(Number(o.source_ms)).toLocaleString()}</p>
        <p>Expected value {o.expected_value==null?'Unavailable':String(o.expected_value)}</p>
        <p>Reasons · {list(o.reasons)}</p>
      </section>
      <section className="panel market-panel"><h2>Preliminary scoring</h2>
        {obj(o.score)&&<><p>Score {String(o.score.preliminary)} · Evidence {String(o.score.evidence_strength)}</p>
          {fields(o.score.components)}<p>Uncertainty · {list(o.score.uncertainty)}</p></>}
      </section>
      <section className="panel market-panel"><h2>Execution feasibility</h2>
        {obj(o.feasibility)&&<>{fields(Object.fromEntries(Object.entries(o.feasibility).filter(([k])=>k!=='reasons')))}<p>Flags · {list(o.feasibility.reasons)}</p></>}
      </section>
      <section className="panel market-panel"><h2>Market regime</h2>
        {obj(o.regime)&&Object.entries(o.regime).map(([k,v])=>obj(v)&&<p key={k}>{title(k)} · {title(v.label)}</p>)}
        <p>Higher timeframes · {list(o.higher_timeframes)}</p>
      </section>
      <section className="panel market-panel"><h2>Supporting indicators</h2>{fields(o.indicators)}</section>
    </>}
    <section className="panel market-panel"><h2>Lifecycle and ranking history</h2>
      {history.isError?<p>History unavailable.</p>:history.data&&<>
        {Array.isArray(history.data.events)&&history.data.events.filter(obj).map((e,i)=><p key={i}>{title(e.from)} → {title(e.to)} · {title(e.reason)}</p>)}
        {Array.isArray(history.data.snapshots)&&history.data.snapshots.filter(obj).map((s,i)=><p key={i}>{new Date(Number(s.at_ms)).toLocaleString()} · Rank {String(s.rank??'—')}</p>)}
      </>}
    </section>
  </>
}
