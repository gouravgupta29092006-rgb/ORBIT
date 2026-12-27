import { useQuery } from '@tanstack/react-query'
import { NavLink, Route, Routes } from 'react-router-dom'
import {
  Activity, BarChart3, Bot, ChartNoAxesCombined, ChevronRight, CircleDollarSign,
  Cpu, FlaskConical, History, LayoutDashboard, List, Radar, Settings, Shield,
  ShieldCheck, Terminal, Wallet, Waves, type LucideIcon,
} from 'lucide-react'
import { useState } from 'react'
import { getJson, isAgentStatuses, isHealth, isModelStatus } from './api'
import { MarketDetail, MarketScanner, ProviderHealth } from './MarketViews'
import { QuantView } from './QuantView'
import { BacktestView } from './BacktestView'
import { RegimeView } from './RegimeView'
import { OpportunityView, OpportunityDetail } from './OpportunityView'

type Page = { name: string; path: string; icon: LucideIcon; description: string }
const pages: Page[] = [
  { name: 'Command Centre', path: '/', icon: LayoutDashboard, description: 'Overview of the local trading desk.' },
  { name: 'Agent Network', path: '/agents', icon: Bot, description: 'Monitor the ten planned research roles and local model availability.' },
  { name: 'Market Scanner', path: '/markets', icon: Radar, description: 'Explore market providers and discovered trading pairs.' },
  { name: 'Quantitative Intelligence', path: '/quant', icon: Waves, description: 'Inspect deterministic quantitative features.' },
  { name: 'Market Regimes', path: '/regimes', icon: Radar, description: 'Inspect descriptive market conditions.' },
  { name: 'Opportunity Intelligence', path: '/opportunities', icon: Activity, description: 'Review preliminary research candidates.' },
  { name: 'Token Intelligence', path: '/tokens', icon: ShieldCheck, description: 'Inspect token metadata and security evidence.' },
  { name: 'Trading Terminal', path: '/terminal', icon: Terminal, description: 'Review execution state and paper orders.' },
  { name: 'Strategy Lab', path: '/strategies', icon: FlaskConical, description: 'Review strategy definitions and evaluation evidence.' },
  { name: 'Backtesting', path: '/backtesting', icon: ChartNoAxesCombined, description: 'Review reproducible historical experiments.' },
  { name: 'Portfolio', path: '/portfolio', icon: BarChart3, description: 'Inspect positions and portfolio exposure.' },
  { name: 'Wallet & Treasury', path: '/treasury', icon: Wallet, description: 'Review reconciled account balances and ledger entries.' },
  { name: 'Risk Centre', path: '/risk', icon: Shield, description: 'Review risk limits and deterministic decisions.' },
  { name: 'Trade History', path: '/trades', icon: History, description: 'Review verified order and fill history.' },
  { name: 'Analytics', path: '/analytics', icon: Activity, description: 'Review measured performance and risk analytics.' },
  { name: 'System Logs', path: '/logs', icon: List, description: 'Review application events and audit records.' },
  { name: 'Settings', path: '/settings', icon: Settings, description: 'Review local application configuration.' },
]

function Sidebar() {
  const [open, setOpen] = useState(false)
  return <aside className={`sidebar ${open ? 'sidebar-open' : ''}`}>
    <div className="brand">
      <div className="brand-mark"><Waves size={25} strokeWidth={2.4} /></div>
      <div><strong>ORBIT</strong><small>QUANTITATIVE DESK</small></div>
      <button className="menu-toggle" onClick={() => setOpen(!open)} aria-expanded={open}>Menu</button>
    </div>
    <nav aria-label="Main navigation">
      <div className="nav-label">WORKSPACE</div>
      {pages.map(({ name, path, icon: Icon }) =>
        <NavLink key={path} to={path} end={path === '/'} onClick={() => setOpen(false)}>
          <Icon size={17} strokeWidth={1.7} /><span>{name}</span>
        </NavLink>,
      )}
    </nav>
    <div className="sidebar-foot"><span className="dot teal" /> Local workspace <span className="version">v0.1</span></div>
  </aside>
}

function useDeskStatus() {
  const core = useQuery({
    queryKey: ['core-status'],
    queryFn: ({ signal }) => getJson('/api/v1/health', isHealth, signal),
    refetchInterval: 15000,
  })
  const model = useQuery({
    queryKey: ['model-status'],
    queryFn: ({ signal }) => getJson('/api/v1/ai/model/status', isModelStatus, signal),
    refetchInterval: 30000,
  })
  return { core, model }
}

function StatusBadge({ label, active = false }: { label: string; active?: boolean }) {
  return <span className={`badge ${active ? 'badge-active' : ''}`}><span className={`dot ${active ? 'teal' : ''}`} />{label}</span>
}

function CommandCentre() {
  const { core, model } = useDeskStatus()
  const coreLabel = core.isPending ? 'Connecting' : core.isError ? 'Disconnected' : 'Online'
  const modelLabel = model.isPending ? 'Connecting' : model.isError ? 'Disconnected' : model.data.status
  return <>
    <div className="eyebrow"><span className="line" /> DESK OVERVIEW</div>
    <h1>Command Centre</h1>
    <p className="subtitle">Your local quantitative trading workspace.</p>
    <section className="banner">
      <div className="banner-icon"><ShieldCheck size={25} /></div>
      <div><div className="banner-title">Paper environment</div>
        <p>Live trading is disabled. Execution is not yet available.</p></div>
      <StatusBadge label="SAFE MODE" active />
    </section>
    <div className="section-heading"><h2>Portfolio overview</h2><span>Awaiting treasury integration</span></div>
    <div className="metrics">
      {[
        ['Total equity', CircleDollarSign], ['Available capital', Wallet],
        ['Invested capital', BarChart3], ["Today's P&L", Activity],
      ].map(([label, Icon]) => {
        const MetricIcon = Icon as LucideIcon
        return <article className="metric" key={label as string}>
          <MetricIcon size={19} /><div className="metric-label">{label as string}</div>
          <strong>—</strong><small>No reconciled data</small>
        </article>
      })}
    </div>
    <div className="panel-grid">
      <section className="panel">
        <div className="panel-title"><h2>System health</h2><Cpu size={19} /></div>
        <div className="status-row"><span>Rust core</span><StatusBadge label={coreLabel} active={core.isSuccess} /></div>
        <div className="status-row"><span>Local model</span><StatusBadge label={modelLabel} active={model.data?.status === 'available'} /></div>
      </section>
      <section className="panel">
        <div className="panel-title"><h2>Active positions</h2><Activity size={19} /></div>
        <div className="empty"><div className="empty-icon"><ChartNoAxesCombined size={22} /></div>
          <strong>No position data</strong><p>Position management is planned for a later milestone.</p></div>
      </section>
    </div>
    <div className="panel-grid"><ProviderHealth /></div>
    <div className="panel-grid">
      <section className="panel">
        <div className="panel-title"><h2>Market regime</h2><Radar size={19} /></div>
        <div className="status-row"><span>Classification</span><StatusBadge label="Unavailable" /></div>
      </section>
      <section className="panel">
        <div className="panel-title"><h2>Recent events</h2><List size={19} /></div>
        <p className="subtitle">No event stream is available yet.</p>
      </section>
    </div>
    {(core.isError || model.isError) && <p className="error" role="status">A local service is unreachable. Check the startup scripts and retry.</p>}
  </>
}

function AgentNetwork() {
  const agents = useQuery({
    queryKey: ['agents-status'],
    queryFn: ({ signal }) => getJson('/api/v1/agents/status', isAgentStatuses, signal),
  })
  return <>
    <div className="eyebrow"><span className="line" /> WORKSPACE</div>
    <h1>Agent Network</h1>
    <p className="subtitle">Planned specialist roles reported by the core service.</p>
    <section className="panel planned">
      {agents.isPending ? <p>Loading agent status…</p>
        : agents.isError ? <p role="status">Core service unavailable.</p>
        : agents.data.length === 0 ? <p>No roles reported.</p>
        : agents.data.map(agent => <div className="status-row" key={agent.role}>
          <span>{agent.role}</span><StatusBadge label={agent.status.replaceAll('_', ' ')} />
        </div>)}
    </section>
  </>
}

function PlannedPage({ page }: { page: Page }) {
  const Icon = page.icon
  return <>
    <div className="eyebrow"><span className="line" /> WORKSPACE</div>
    <h1>{page.name}</h1><p className="subtitle">{page.description}</p>
    <section className="panel planned"><div className="empty-icon"><Icon size={24} /></div>
      <h2>Not available yet</h2><p>This capability is planned for a future milestone.</p>
    </section>
  </>
}

export function App() {
  return <div className="shell"><Sidebar /><main>
    <header className="topbar"><span>ORBIT DESK <ChevronRight size={14} /> Workspace</span>
      <StatusBadge label="Paper mode" active /></header>
    <div className="content"><Routes>
      <Route path="/" element={<CommandCentre />} />
      <Route path="/agents" element={<AgentNetwork />} />
      <Route path="/markets" element={<MarketScanner />} />
      <Route path="/markets/:pairId" element={<MarketDetail />} />
      <Route path="/quant" element={<QuantView />} />
      <Route path="/regimes" element={<RegimeView />} />
      <Route path="/opportunities" element={<OpportunityView />} />
      <Route path="/opportunities/:id" element={<OpportunityDetail />} />
      <Route path="/backtesting" element={<BacktestView />} />
      <Route path="/strategies" element={<BacktestView />} />
      {pages.slice(6).filter(page => page.path !== '/backtesting' && page.path !== '/strategies').map(page => <Route key={page.path} path={page.path} element={<PlannedPage page={page} />} />)}
      <Route path="*" element={<p>Page not found.</p>} />
    </Routes></div>
  </main></div>
}
