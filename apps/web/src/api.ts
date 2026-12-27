export interface SystemStatus {
  mode: string
  live_trading: string
  execution: string
  version: string
}

export interface Health {
  status: string
  service: string
}

export interface ModelStatus {
  provider: string
  model: string | null
  status: 'unconfigured' | 'available' | 'unavailable'
}

export interface AgentStatus {
  role: string
  status: string
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

export function isHealth(value: unknown): value is Health {
  return isRecord(value) && value.status === 'ok' && value.service === 'core'
}

export function isModelStatus(value: unknown): value is ModelStatus {
  return isRecord(value) && typeof value.provider === 'string'
    && (value.model === null || typeof value.model === 'string')
    && typeof value.status === 'string'
    && ['unconfigured', 'available', 'unavailable'].includes(value.status)
}

export function isAgentStatuses(value: unknown): value is AgentStatus[] {
  return Array.isArray(value) && value.every(item =>
    isRecord(item) && typeof item.role === 'string' && typeof item.status === 'string')
}

export async function getJson<T>(
  path: string, validate: (value: unknown) => value is T, signal?: AbortSignal,
): Promise<T> {
  const response = await fetch(path, { signal, headers: { Accept: 'application/json' } })
  if (!response.ok) throw new Error(`Request failed (${response.status})`)
  const data: unknown = await response.json()
  if (!validate(data)) throw new Error('Invalid service response')
  return data
}
