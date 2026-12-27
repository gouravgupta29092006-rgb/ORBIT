import { render, screen, fireEvent } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import { App } from '../src/App'

afterEach(() => vi.unstubAllGlobals())
it('shows regime evidence, alignment and transitions', async () => {
  vi.stubGlobal('fetch', vi.fn(async (path: string) => ({
    ok: true, json: async () => path.includes('/summary')
      ? { trend_alignment: 'disagreement', volatility_disagreement: true, short_term: [{ timeframe: '1m', trend: 'bullish' }], long_term: [], excluded_timeframes: ['1d'] }
      : path.includes('/transitions') ? { data: [{ dimension: 'trend', from: 'sideways', to: 'strong_bullish', close_ms: 1700000000000 }] }
      : { data: [{ quality: 'valid', stale: false, close_ms: 1700000000000,
          dimensions: { trend: { label: 'strong_bullish', score: 86, explanation: 'Evidence agrees', supporting: ['EMA ordering'] },
            structure: { label: 'potential_bullish_breakout', score: 50, explanation: 'Channel crossed' } },
          indicators: { ema_9: '100' } }] }
  })))
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  render(<QueryClientProvider client={client}><MemoryRouter initialEntries={['/regimes']}><App /></MemoryRouter></QueryClientProvider>)
  expect(await screen.findByText('strong bullish')).toBeInTheDocument()
  expect(screen.getByText('potential bullish breakout')).toBeInTheDocument()
  expect(await screen.findByText('Trend alignment · disagreement')).toBeInTheDocument()
  expect(await screen.findByText(/sideways → strong_bullish/)).toBeInTheDocument()
  fireEvent.change(screen.getByLabelText('Timeframe'), { target: { value: '4h' } })
  expect(screen.getByLabelText('Timeframe')).toHaveValue('4h')
})
