import { http } from './client'
import type {
  A2aAgentListResponse,
  A2aAgentResponse,
  A2aInvokeRequest,
  A2aInvokeResponse,
  A2aRegistryStatusResponse,
} from './types'

/** List registered A2A agents with heartbeat and online state (admin view). */
export async function listA2aAgents(): Promise<A2aAgentListResponse> {
  const response = await http.get<A2aAgentListResponse>('/api/v1/a2a/agents')
  return response.data
}

/** Fetch one registered A2A agent by its endpoint URL. */
export async function getA2aAgent(url: string): Promise<A2aAgentResponse> {
  const response = await http.get<A2aAgentResponse>(
    `/api/v1/a2a/agents/${encodeURIComponent(url)}`,
  )
  return response.data
}

/**
 * Test-invoke a registered A2A agent with a text message.
 *
 * Upstream agent failures still resolve with HTTP 200 and `ok: false`; only
 * request validation, auth and lookup failures reject.
 */
export async function invokeA2aAgent(
  url: string,
  payload: A2aInvokeRequest,
): Promise<A2aInvokeResponse> {
  const response = await http.post<A2aInvokeResponse>(
    `/api/v1/a2a/agents/${encodeURIComponent(url)}`,
    payload,
  )
  return response.data
}

/** Remove an A2A agent registration immediately. */
export async function deleteA2aAgent(url: string): Promise<void> {
  await http.delete(`/api/v1/a2a/agents/${encodeURIComponent(url)}`)
}

/** Fetch A2A registry settings, central agent card and agent counts. */
export async function getA2aStatus(): Promise<A2aRegistryStatusResponse> {
  const response = await http.get<A2aRegistryStatusResponse>('/api/v1/a2a/status')
  return response.data
}
