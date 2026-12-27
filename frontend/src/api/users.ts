import { http } from './client'
import type {
  CreateUserRequest,
  UpdateUserRequest,
  UserListResponse,
  UserResponse,
} from './types'

/** List all users. */
export async function listUsers(): Promise<UserListResponse> {
  const response = await http.get<UserListResponse>('/api/v1/users')
  return response.data
}

/** Fetch one user by id. */
export async function getUser(id: string): Promise<UserResponse> {
  const response = await http.get<UserResponse>(`/api/v1/users/${encodeURIComponent(id)}`)
  return response.data
}

/** Create a user. */
export async function createUser(payload: CreateUserRequest): Promise<UserResponse> {
  const response = await http.post<UserResponse>('/api/v1/users', payload)
  return response.data
}

/** Replace a user's mutable fields. */
export async function updateUser(id: string, payload: UpdateUserRequest): Promise<UserResponse> {
  const response = await http.put<UserResponse>(`/api/v1/users/${encodeURIComponent(id)}`, payload)
  return response.data
}

/** Delete a user. */
export async function deleteUser(id: string): Promise<void> {
  await http.delete(`/api/v1/users/${encodeURIComponent(id)}`)
}
