import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { getJson } from './api'
import { useLocation } from 'react-router-dom'

type Obj=Record<string,unknown>
const obj=(v:unknown):v is Obj=>typeof v==='object'&&v!==null
const page=(v:unknown):v is {data:Obj[]}=>obj(v)&&Array.isArray(v.data)&&v.data.every(obj)
const label=(v:unknown)=>String(v??'Unavailable').replaceAll('_',' ')
const number=(v:unknown)=>v==null?null:Number.isFinite(Number(v))?Number(v):null
const day=(offset:number)=>new Date(Date.now()+offset*86400000).toISOString().slice(0,10)
const dateMs=(s:string)=>Date.parse(s+'T00:00:00Z')
function Curve({rows,field}:{rows:Obj[];field:string}) {
  const values=rows.map(r=>number(r[field])).filter((v):v is number=>v!==null)
  if(values.length<2)return <p>Insufficient observations.</p>
  const min=Math.min(...values),max=Math.max(...values),range=max-min||1
  const points=values.map((v,i)=>(10+i*580/(values.length-1))+','+(140-(v-min)*130/range)).join(' ')
  return <svg role="img" aria-label={label(field)+' curve'} viewBox="0 0 600 150" style={{width:'100%',maxHeight:220}}>
    <polyline points={points} fill="none" stroke="currentColor" strokeWidth="2" />
  </svg>
}
function Values({value}:{value:unknown}) {
  return obj(value)?<div>{Object.entries(value).map(([k,v])=><div className="status-row" key={k}>
    <span>{label(k)}</span><strong>{obj(v)||Array.isArray(v)?JSON.stringify(v):label(v)}</strong>
  </div>)}</div>:<p>Unavailable.</p>
}
export function BacktestView() {
  const client=useQueryClient()
  const location=useLocation()
  const [strategy,setStrategy]=useState('trend')
  const [pair,setPair]=useState('bybit:BTCUSDT')
  const [tf,setTf]=useState('1h,4h')
  const [start,setStart]=useState(day(-30)),[end,setEnd]=useState(day(0))
  const [stop,setStop]=useState('0.02'),[take,setTake]=useState('0.04'),[allocation,setAllocation]=useState('0.1'),[hold,setHold]=useState('12')
  const [capital,setCapital]=useState('10000'),[fee,setFee]=useState('10'),[spread,setSpread]=useState('10')
  const [slippage,setSlippage]=useState('5'),[impact,setImpact]=useState('5')
  const [model,setModel]=useState('market'),[assumed,setAssumed]=useState(false)
  const [token,setToken]=useState(''),[message,setMessage]=useState(''),[busy,setBusy]=useState(false)
  const [selected,setSelected]=useState(''),[compare,setCompare]=useState<string[]>([])
  const strategies=useQuery({queryKey:['bt-strategies'],queryFn:({signal})=>getJson('/api/v1/backtests/strategies',page,signal)})
  const experiments=useQuery({queryKey:['backtests'],queryFn:({signal})=>getJson('/api/v1/backtests?limit=100',page,signal),refetchInterval:15000})
  async function submit(e:FormEvent) {
    e.preventDefault();setMessage('');setBusy(true)
    try {
      const base=strategies.data?.data.find(s=>s.name===strategy)
      if(!base) throw new Error('Strategy definitions unavailable.')
      const r=await fetch('/api/v1/backtests',{method:'POST',headers:{'Content-Type':'application/json',Authorization:'Bearer '+token},
        body:JSON.stringify({strategy,pairs:pair.split(',').map(s=>s.trim()).filter(Boolean),timeframes:tf.split(',').map(s=>s.trim()),
          start_ms:dateMs(start),end_ms:dateMs(end),capital,
          execution:{model,fee_bps:fee,spread_bps:spread,slippage_bps:slippage,impact_bps:impact},
          strategy_override:{...base,version:'custom-1',stop_fraction:stop,take_fraction:take,allocation_fraction:allocation,max_hold_bars:Number(hold)},
          criteria:{},allow_backfill_assumption:assumed,embargo_bars:1,walk_windows:3})})
      if(!r.ok) throw new Error(r.status===401?'Simulation token required.':r.status===409?'A simulation is already running.':'Configuration or service unavailable.')
      const result:unknown=await r.json()
      if(!obj(result)||typeof result.id!=='string') throw new Error('Invalid response.')
      setSelected(result.id);setMessage(result.created?'Simulation created.':'Existing identical experiment selected.')
      await client.invalidateQueries({queryKey:['backtests']})
    } catch(err) {setMessage(err instanceof Error?err.message:'Simulation unavailable.')}
    finally {setBusy(false);setToken('')}
  }
  return <>
    <div className="eyebrow"><span className="line"/> RESEARCH</div>
    <h1>{location.pathname==='/strategies'?'Strategy Lab':'Backtesting'}</h1><p className="subtitle">Historical simulations only. Results do not authorise trading.</p>
    <section className="panel market-panel"><h2>New experiment</h2>
      <form onSubmit={submit}>
        <div className="market-filters">
          <label>Strategy <select value={strategy} onChange={e=>setStrategy(e.target.value)}>{(strategies.data?.data??[]).map(s=>
            <option key={String(s.name)} value={String(s.name)}>{label(s.name)} v{String(s.version)}</option>)}</select></label>
          <label>Pairs (comma separated) <input value={pair} onChange={e=>setPair(e.target.value)} required /></label>
          <label>Timeframes (comma separated) <input value={tf} onChange={e=>setTf(e.target.value)} required /></label>
          <label>Start UTC <input type="date" value={start} onChange={e=>setStart(e.target.value)} required /></label>
          <label>End UTC (exclusive) <input type="date" value={end} onChange={e=>setEnd(e.target.value)} required /></label>
          <label>Starting capital <input value={capital} onChange={e=>setCapital(e.target.value)} required /></label>
          {([['Stop fraction',stop,setStop],['Take fraction',take,setTake],['Allocation fraction',allocation,setAllocation],['Maximum hold bars',hold,setHold]] as const)
            .map(([name,val,set])=><label key={name}>{name} <input value={val} onChange={e=>set(e.target.value)} required /></label>)}
          <label>Execution model <select value={model} onChange={e=>setModel(e.target.value)}><option value="market">Market</option><option value="limit">Limit</option></select></label>
          {([['Fee bps',fee,setFee],['Spread bps',spread,setSpread],['Slippage bps',slippage,setSlippage],['Impact bps',impact,setImpact]] as const)
            .map(([name,val,set])=><label key={name}>{name} <input value={val} onChange={e=>set(e.target.value)} required /></label>)}
          <label>Simulation token <input type="password" autoComplete="off" value={token} onChange={e=>setToken(e.target.value)} required /></label>
        </div>
        <label><input type="checkbox" checked={assumed} onChange={e=>setAssumed(e.target.checked)} /> Assume historical backfill publication times</label>
        <p>Assumed publication times prevent validated status. Trend and momentum require higher-timeframe evidence. Costs are simulation assumptions.</p>
        <button disabled={busy || !strategies.data} type="submit">{busy?'Submitting…':'Run simulation'}</button>
        {message&&<p role="status">{message}</p>}
      </form>
      <details><summary>Strategy definitions</summary>{strategies.data?.data.map(s=><div key={String(s.name)}><h3>{label(s.name)}</h3><Values value={s}/></div>)}</details>
    </section>
    <section className="panel market-panel"><h2>Experiments</h2>
      {experiments.isError?<p>Experiments unavailable.</p>:experiments.isPending?<p>Loading…</p>:!experiments.data.data.length?<p>No experiments yet.</p>:
        experiments.data.data.map(r=><div className="status-row" key={String(r.id)}>
          <button onClick={()=>setSelected(String(r.id))}>{String(r.id)}</button>
          <span>{label(r.strategy)} · {label(r.status)} · {obj(r.summary)?label(r.summary.validation_status):''}</span>
          <label><input type="checkbox" checked={compare.includes(String(r.id))} onChange={e=>setCompare(old=>
            e.target.checked?[...old,String(r.id)].slice(0,4):old.filter(v=>v!==r.id))}/> Compare</label>
        </div>)}
    </section>
    {selected&&<Experiment id={selected}/>}
    {compare.length>0&&<section className="panel market-panel"><h2>Experiment comparison</h2>
      {compare.map(id=><Comparison key={id} id={id}/>)}</section>}
  </>
}
function Comparison({id}:{id:string}) {
  const q=useQuery({queryKey:['bt-detail',id],queryFn:({signal})=>getJson('/api/v1/backtests/'+id,obj,signal),refetchInterval:15000})
  return <article><h3>{id}</h3>{q.data&&obj(q.data.summary)?<><p>{label(q.data.summary.validation_status)}</p>
    {obj(q.data.summary.metrics)&&<p>Gross {label(q.data.summary.metrics.gross_return)} · Net {label(q.data.summary.metrics.net_return)}</p>}</>:<p>Unavailable.</p>}</article>
}
function Experiment({id}:{id:string}) {
  const [offset,setOffset]=useState(0)
  const q=useQuery({queryKey:['bt-detail',id],queryFn:({signal})=>getJson('/api/v1/backtests/'+id,obj,signal),refetchInterval:10000})
  const ready=q.data?.status==='completed'
  const equity=useQuery({queryKey:['bt-equity',id],enabled:ready,queryFn:({signal})=>getJson('/api/v1/backtests/'+id+'/equity?limit=500&stride=50',page,signal)})
  const trades=useQuery({queryKey:['bt-trades',id,offset],enabled:ready,queryFn:({signal})=>getJson('/api/v1/backtests/'+id+'/trades?limit=50&offset='+offset,page,signal)})
  const windows=useQuery({queryKey:['bt-windows',id],enabled:ready,queryFn:({signal})=>getJson('/api/v1/backtests/'+id+'/validation',page,signal)})
  const summary=obj(q.data?.summary)?q.data.summary:{}
  return <section className="panel market-panel"><h2>Experiment {id}</h2>
    <p>Status {label(q.data?.status)} · Validation {label(summary.validation_status)}</p>
    <details><summary>Configuration</summary><Values value={q.data?.config}/><Values value={q.data?.strategy}/></details>
    <h3>Coverage and warnings</h3>
    {Array.isArray(summary.coverage)&&summary.coverage.filter(obj).map((c,i)=><Values key={i} value={c}/>)}
    <p>{Array.isArray(summary.reasons)?summary.reasons.map(label).join(' · '):''}</p>
    {ready&&<>
      <h3>Simulated performance</h3><Values value={summary.metrics}/>
      <h3>Equity curve</h3><Curve rows={equity.data?.data??[]} field="equity"/>
      <h3>Drawdown curve</h3><Curve rows={equity.data?.data??[]} field="drawdown"/>
      <h3>Walk-forward and out-of-sample</h3>
      {windows.data?.data.map((w,i)=><details key={i}><summary>{label(w.kind)}</summary><Values value={w.metrics}/></details>)}
      <h3>Regime, asset and period breakdown</h3><Values value={summary.breakdown}/>
      <h3>Cost stress and sensitivity</h3><Values value={summary.stress}/><pre>{JSON.stringify(summary.sensitivity,null,2)}</pre>
      <h3>Simulated trades</h3>
      {trades.data?.data.map((t,i)=><p key={i}>{String(t.pair)} · Net P&amp;L {label(t.net_pnl)} · {label(t.reason)}</p>)}
      <button disabled={offset===0} onClick={()=>setOffset(v=>Math.max(0,v-50))}>Previous</button>
      <button disabled={(trades.data?.data.length??0)<50} onClick={()=>setOffset(v=>v+50)}>Next</button>
    </>}
  </section>
}
