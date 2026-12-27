import { render, screen } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { App } from '../src/App'

function renderPage(path = '/') {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(<QueryClientProvider client={client}>
    <MemoryRouter initialEntries={[path]}><App /></MemoryRouter>
  </QueryClientProvider>)
}

describe('workspace', () => {
  afterEach(() => vi.unstubAllGlobals())
  it('shows honest empty states and service status', async () => {
    vi.stubGlobal('fetch', vi.fn(async (path: string) => ({
      ok: true,
      json: async () => path.includes('/markets/')
        ? { data: [], limit: 50, offset: 0, next_offset: null }
        : path.includes('/ai/')
        ? { provider: 'ollama', model: null, status: 'unconfigured' }
        : { status: 'ok', service: 'core' },
    })))
    renderPage()
    expect(screen.getByRole('heading', { name: 'Command Centre' })).toBeInTheDocument()
    expect(screen.getAllByText('No reconciled data')).toHaveLength(4)
    expect(await screen.findByText('Online')).toBeInTheDocument()
    expect(await screen.findByText('unconfigured')).toBeInTheDocument()
  })
  it('shows planned capabilities without fake controls', () => {
    renderPage('/portfolio')
    expect(screen.getByRole('heading', { name: 'Portfolio' })).toBeInTheDocument()
    expect(screen.getByText('Not available yet')).toBeInTheDocument()
  })
  it('shows the roles reported by the core', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => ({
      ok: true,
      json: async () => [{ role: 'Market Scanner', status: 'not_implemented' }],
    })))
    renderPage('/agents')
    expect(await screen.findByText('not implemented')).toBeInTheDocument()
    expect(screen.getAllByText('Market Scanner')).toHaveLength(2)
  })
  it('reports malformed service responses as disconnected', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => null })))
    renderPage()
    expect(await screen.findByText(/A local service is unreachable/)).toBeInTheDocument()
    expect(screen.getAllByText('Disconnected')).toHaveLength(2)
  })
})
