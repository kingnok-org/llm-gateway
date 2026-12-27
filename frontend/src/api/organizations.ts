import { http } from './client'
import type {
  CreateOrganizationRequest,
  OrganizationListResponse,
  OrganizationResponse,
  UpdateOrganizationRequest,
} from './types'

/** List all organizations. */
export async function listOrganizations(): Promise<OrganizationListResponse> {
  const response = await http.get<OrganizationListResponse>('/api/v1/organizations')
  return response.data
}

/** Fetch one organization by id. */
export async function getOrganization(id: string): Promise<OrganizationResponse> {
  const response = await http.get<OrganizationResponse>(
    `/api/v1/organizations/${encodeURIComponent(id)}`,
  )
  return response.data
}

/** Create an organization. */
export async function createOrganization(
  payload: CreateOrganizationRequest,
): Promise<OrganizationResponse> {
  const response = await http.post<OrganizationResponse>('/api/v1/organizations', payload)
  return response.data
}

/** Replace an organization's mutable fields. */
export async function updateOrganization(
  id: string,
  payload: UpdateOrganizationRequest,
): Promise<OrganizationResponse> {
  const response = await http.put<OrganizationResponse>(
    `/api/v1/organizations/${encodeURIComponent(id)}`,
    payload,
  )
  return response.data
}

/** Delete an organization. */
export async function deleteOrganization(id: string): Promise<void> {
  await http.delete(`/api/v1/organizations/${encodeURIComponent(id)}`)
}
