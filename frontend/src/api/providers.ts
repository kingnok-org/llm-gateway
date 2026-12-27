import { http } from './client'
import type {
  CreateProviderRequest,
  HealthResponse,
  ProviderListResponse,
  ProviderResponse,
  ProviderTestResponse,
  TestProviderRequest,
  UpdateProviderRequest,
} from './types'

/** List all providers configured in the gateway. */
export async function listProviders(): Promise<ProviderListResponse> {
  const response = await http.get<ProviderListResponse>('/api/v1/providers')
  return response.data
}

/** Fetch one provider by id. */
export async function getProvider(id: string): Promise<ProviderResponse> {
  const response = await http.get<ProviderResponse>(`/api/v1/providers/${encodeURIComponent(id)}`)
  return response.data
}

/** Create a provider. */
export async function createProvider(payload: CreateProviderRequest): Promise<ProviderResponse> {
  const response = await http.post<ProviderResponse>('/api/v1/providers', payload)
  return response.data
}

/** Replace a provider's mutable fields. Omitting `api_key` keeps the stored key. */
export async function updateProvider(id: string, payload: UpdateProviderRequest): Promise<ProviderResponse> {
  const response = await http.put<ProviderResponse>(`/api/v1/providers/${encodeURIComponent(id)}`, payload)
  return response.data
}

/** Delete a provider. */
export async function deleteProvider(id: string): Promise<void> {
  await http.delete(`/api/v1/providers/${encodeURIComponent(id)}`)
}

/** Test connectivity to a configured provider with its stored credentials. */
export async function testProvider(id: string): Promise<ProviderTestResponse> {
  const response = await http.post<ProviderTestResponse>(
    `/api/v1/providers/${encodeURIComponent(id)}/test`,
  )
  return response.data
}

/** Test connectivity using unsaved form values and return the upstream model names. */
export async function testProviderDraft(payload: TestProviderRequest): Promise<ProviderTestResponse> {
  const response = await http.post<ProviderTestResponse>('/api/v1/providers/test', payload)
  return response.data
}

/** Gateway liveness and version info. */
export async function getHealth(): Promise<HealthResponse> {
  const response = await http.get<HealthResponse>('/healthz')
  return response.data
}
