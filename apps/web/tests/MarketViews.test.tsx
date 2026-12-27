import { render, screen, fireEvent } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import { App } from '../src/App'

function mount() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(<QueryClientProvider client={client}><MemoryRouter initialEntries={['/markets']}><App /></MemoryRouter></QueryClientProvider>)
}
afterEach(() => vi.unstubAllGlobals())
it('renders provider health and observations with source labels', async () => {
  vi.stubGlobal('fetch', vi.fn(async (path: string) => ({
    ok: true, json: async () => ({
      limit: 50, offset: 0, next_offset: null,
      data: path.includes('/health')
        ? [{ provider: 'binance', status: 'connected', last_success_ms: 1700000000000, last_error: null, stale: false }]
        : [{ pair_id: 'binance:BTCUSDT', provider: 'binance', base_symbol: 'BTC', quote_symbol: 'USDT',
          stale: false, last: '12.50', price_unit: 'quote', volume_24h: '3',
          volume_unit: 'base', change_24h_fraction: '0.01', source_ms: 1700000000000, received_ms: 1700000000000, estimated: false }],
    }),
  })))
  mount()
  expect(await screen.findByText('connected')).toBeInTheDocument()
  expect(await screen.findByText('BTC/USDT')).toBeInTheDocument()
  expect(screen.getByText('1.00%')).toBeInTheDocument()
  fireEvent.change(screen.getByLabelText('Asset or pair'), { target: { value: 'BTC' } })
  expect(screen.getByLabelText('Asset or pair')).toHaveValue('BTC')
})
it('shows empty and invalid response states', async () => {
  vi.stubGlobal('fetch', vi.fn(async (path: string) => ({
    ok: true, json: async () => path.includes('/health')
      ? { data: [], limit: 50, offset: 0, next_offset: null } : null,
  })))
  mount()
  expect(await screen.findByText('No providers registered.')).toBeInTheDocument()
  expect(await screen.findByText('Market data unavailable. Check the core service.')).toBeInTheDocument()
})
it('labels Solana data as unverified and displays separate health signals', async () => {
  vi.stubGlobal('fetch', vi.fn(async (path: string) => ({
    ok: true, json: async () => ({
      limit: 50, offset: 0, next_offset: null,
      data: path.includes('/health') ? [{
        provider: 'solana', status: 'partial', last_success_ms: null, last_error: 'partial_data', stale: false,
        network_status: 'reachable', ingestion_status: 'partial', quality_status: 'degraded', freshness_status: 'fresh',
      }] : [],
    }),
  })))
  mount()
  expect(await screen.findByText('DEX Screener estimates · unverified')).toBeInTheDocument()
  expect(screen.getByText('Network reachable · Ingestion partial · Quality degraded · Freshness fresh')).toBeInTheDocument()
})
