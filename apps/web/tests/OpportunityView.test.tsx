import { render, screen, fireEvent } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import { App } from '../src/App'

afterEach(() => vi.unstubAllGlobals())
function mount(path:string) {
  const client=new QueryClient({defaultOptions:{queries:{retry:false}}})
  return render(<QueryClientProvider client={client}><MemoryRouter initialEntries={[path]}><App/></MemoryRouter></QueryClientProvider>)
}
const opportunity={id:'opp-1234567890abcdef',pair:'binance:BTCUSDT',category:'trend',direction:'bullish',
  timeframe:'1h',stage:'continuation',status:'ranked',reference_price:'100',source_ms:1700000000000,
  higher_timeframes:['4h'],expected_value:null,regime:{trend:{label:'strong_bullish'}},
  score:{preliminary:80,evidence_strength:75,components:{signal:80},uncertainty:['outcome_calibration_unavailable']},
  feasibility:{depth_sufficient:true,round_trip_bps:null,reasons:['fees_unavailable']},
  indicators:{ema_9:'99'},reasons:[]}
it('renders preliminary rankings and filters',async()=>{
  vi.stubGlobal('fetch',vi.fn(async(path:string)=>({ok:true,json:async()=>path.includes('/health')?
    {status:'ready',scanned:2,total:3,cycles:1}:{data:[opportunity]}})))
  mount('/opportunities')
  expect(await screen.findByText('binance:BTCUSDT')).toBeInTheDocument()
  expect(screen.getByText('Preliminary 80 / 100')).toBeInTheDocument()
  expect(screen.getByText('Expected value unavailable. Outcomes have not been calibrated.')).toBeInTheDocument()
  fireEvent.change(screen.getByLabelText('Category'),{target:{value:'breakout'}})
  expect(screen.getByLabelText('Category')).toHaveValue('breakout')
})
it('shows evidence, costs and lifecycle history',async()=>{
  vi.stubGlobal('fetch',vi.fn(async(path:string)=>({ok:true,json:async()=>path.includes('/history')?
    {events:[{from:'qualifying',to:'ranked',reason:'ranked'}],snapshots:[]}:opportunity})))
  mount('/opportunities/opp-1234567890abcdef')
  expect(await screen.findByText('Expected value Unavailable')).toBeInTheDocument()
  expect(await screen.findByText(/qualifying → ranked/)).toBeInTheDocument()
  expect(screen.getByText('Supporting indicators')).toBeInTheDocument()
})
