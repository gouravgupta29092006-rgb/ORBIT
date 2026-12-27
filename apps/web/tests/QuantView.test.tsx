import { render, screen, fireEvent } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import { App } from '../src/App'

function mount() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(<QueryClientProvider client={client}><MemoryRouter initialEntries={['/quant']}><App /></MemoryRouter></QueryClientProvider>)
}
afterEach(() => vi.unstubAllGlobals())
it('renders completed features, warm-up and timeframe selection', async () => {
  vi.stubGlobal('fetch', vi.fn(async (path: string) => ({ ok: true, json: async () => ({
    data: path.includes('/markets/tickers') ? [{ pair_id: 'binance:BTCUSDT', provider: 'binance', symbol: 'BTCUSDT' }]
      : [{ pair_id: 'binance:BTCUSDT', interval: '1h', name: 'ema_200', value: null, status: 'insufficient',
        close_ms: 1700000000000, calculated_ms: 1700000001000, available_ms: 1700000000000,
        input_count: 10, stale: true, definition_id: 'v1-test' }],
  }) })))
  mount()
  expect(await screen.findByText('EMA 200')).toBeInTheDocument()
  expect(screen.getByText('insufficient')).toBeInTheDocument()
  fireEvent.change(screen.getByLabelText('Timeframe'), { target: { value: '1d' } })
  expect(screen.getByLabelText('Timeframe')).toHaveValue('1d')
})
it('shows an empty state without observed pairs', async () => {
  vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ data: [] }) })))
  mount()
  expect(await screen.findByText('No spot observations available.')).toBeInTheDocument()
})
