import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import { App } from '../src/App'

afterEach(() => vi.unstubAllGlobals())
function mount() {
  const client=new QueryClient({defaultOptions:{queries:{retry:false}}})
  return render(<QueryClientProvider client={client}><MemoryRouter initialEntries={['/backtesting']}><App/></MemoryRouter></QueryClientProvider>)
}
it('submits a simulation with editable assumptions and clears the token',async()=>{
  const fetchMock=vi.fn(async (_path:string, options?:RequestInit)=>{
    if(options?.method==='POST') return {ok:true,json:async()=>({id:'bt-1234567890abcdef',created:true})}
    if(_path.includes('/strategies')) return {ok:true,json:async()=>({data:[{name:'trend',version:'1',detector:'trend'}]})}
    if(_path.includes('/bt-')) return {ok:true,json:async()=>({status:'completed',summary:{validation_status:'incomplete_data',reasons:['missing_candles']}})}
    return {ok:true,json:async()=>({data:[]})}
  })
  vi.stubGlobal('fetch',fetchMock); mount()
  await screen.findByRole('option',{name:/trend v1/})
  fireEvent.change(screen.getByLabelText('Stop fraction'),{target:{value:'0.03'}})
  fireEvent.change(screen.getByLabelText('Simulation token'),{target:{value:'test-token'}})
  fireEvent.click(screen.getByRole('button',{name:'Run simulation'}))
  await screen.findByText('Simulation created.')
  const post=fetchMock.mock.calls.find(([,options])=>options?.method==='POST')
  expect(JSON.parse(String(post?.[1]?.body)).strategy_override.stop_fraction).toBe('0.03')
  await waitFor(()=>expect(screen.getByLabelText('Simulation token')).toHaveValue(''))
  expect(await screen.findByText(/Validation incomplete data/)).toBeInTheDocument()
})
