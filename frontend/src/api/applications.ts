import { http } from './client'
import type {
  ApplicationListResponse,
  ApplicationResponse,
  CreateApplicationRequest,
  UpdateApplicationRequest,
} from './types'

/** List all applications. */
export async function listApplications(): Promise<ApplicationListResponse> {
  const response = await http.get<ApplicationListResponse>('/api/v1/applications')
  return response.data
}

/** Fetch one application by id. */
export async function getApplication(id: string): Promise<ApplicationResponse> {
  const response = await http.get<ApplicationResponse>(
    `/api/v1/applications/${encodeURIComponent(id)}`,
  )
  return response.data
}

/** Create an application. */
export async function createApplication(
  payload: CreateApplicationRequest,
): Promise<ApplicationResponse> {
  const response = await http.post<ApplicationResponse>('/api/v1/applications', payload)
  return response.data
}

/** Replace an application's mutable fields. */
export async function updateApplication(
  id: string,
  payload: UpdateApplicationRequest,
): Promise<ApplicationResponse> {
  const response = await http.put<ApplicationResponse>(
    `/api/v1/applications/${encodeURIComponent(id)}`,
    payload,
  )
  return response.data
}

/** Delete an application. */
export async function deleteApplication(id: string): Promise<void> {
  await http.delete(`/api/v1/applications/${encodeURIComponent(id)}`)
}
