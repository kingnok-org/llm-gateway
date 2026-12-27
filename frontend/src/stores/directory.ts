import { ref } from 'vue'
import { defineStore } from 'pinia'

import * as applicationsApi from '@/api/applications'
import { getErrorMessage } from '@/api/client'
import * as organizationsApi from '@/api/organizations'
import * as usersApi from '@/api/users'
import type {
  ApplicationResponse,
  CreateApplicationRequest,
  CreateOrganizationRequest,
  CreateUserRequest,
  OrganizationResponse,
  UpdateApplicationRequest,
  UpdateOrganizationRequest,
  UpdateUserRequest,
  UserResponse,
} from '@/api/types'

export const useOrganizationStore = defineStore('organizations', () => {
  const items = ref<OrganizationResponse[]>([])
  const loading = ref(false)
  const error = ref<string | null>(null)
  let requestSequence = 0

  async function fetchOrganizations(): Promise<void> {
    const sequence = ++requestSequence
    loading.value = true
    error.value = null
    try {
      const response = await organizationsApi.listOrganizations()
      if (sequence !== requestSequence) {
        return
      }
      items.value = response.items
    } catch (caught: unknown) {
      if (sequence !== requestSequence) {
        return
      }
      error.value = getErrorMessage(caught)
    } finally {
      if (sequence === requestSequence) {
        loading.value = false
      }
    }
  }

  async function createOrganization(
    payload: CreateOrganizationRequest,
  ): Promise<OrganizationResponse> {
    const created = await organizationsApi.createOrganization(payload)
    items.value = [{ ...created, api_key: null }, ...items.value]
    return created
  }

  async function updateOrganization(
    id: string,
    payload: UpdateOrganizationRequest,
  ): Promise<OrganizationResponse> {
    const updated = await organizationsApi.updateOrganization(id, payload)
    items.value = items.value.map((item) => (item.id === id ? updated : item))
    return updated
  }

  async function deleteOrganization(id: string): Promise<void> {
    await organizationsApi.deleteOrganization(id)
    items.value = items.value.filter((item) => item.id !== id)
  }

  return {
    items,
    loading,
    error,
    fetchOrganizations,
    createOrganization,
    updateOrganization,
    deleteOrganization,
  }
})

export const useUserStore = defineStore('users', () => {
  const items = ref<UserResponse[]>([])
  const loading = ref(false)
  const error = ref<string | null>(null)
  let requestSequence = 0

  async function fetchUsers(): Promise<void> {
    const sequence = ++requestSequence
    loading.value = true
    error.value = null
    try {
      const response = await usersApi.listUsers()
      if (sequence !== requestSequence) {
        return
      }
      items.value = response.items
    } catch (caught: unknown) {
      if (sequence !== requestSequence) {
        return
      }
      error.value = getErrorMessage(caught)
    } finally {
      if (sequence === requestSequence) {
        loading.value = false
      }
    }
  }

  async function createUser(payload: CreateUserRequest): Promise<UserResponse> {
    const created = await usersApi.createUser(payload)
    items.value = [{ ...created, api_key: null }, ...items.value]
    return created
  }

  async function updateUser(id: string, payload: UpdateUserRequest): Promise<UserResponse> {
    const updated = await usersApi.updateUser(id, payload)
    items.value = items.value.map((item) => (item.id === id ? updated : item))
    return updated
  }

  async function deleteUser(id: string): Promise<void> {
    await usersApi.deleteUser(id)
    items.value = items.value.filter((item) => item.id !== id)
  }

  return {
    items,
    loading,
    error,
    fetchUsers,
    createUser,
    updateUser,
    deleteUser,
  }
})

export const useApplicationStore = defineStore('applications', () => {
  const items = ref<ApplicationResponse[]>([])
  const loading = ref(false)
  const error = ref<string | null>(null)
  let requestSequence = 0

  async function fetchApplications(): Promise<void> {
    const sequence = ++requestSequence
    loading.value = true
    error.value = null
    try {
      const response = await applicationsApi.listApplications()
      if (sequence !== requestSequence) {
        return
      }
      items.value = response.items
    } catch (caught: unknown) {
      if (sequence !== requestSequence) {
        return
      }
      error.value = getErrorMessage(caught)
    } finally {
      if (sequence === requestSequence) {
        loading.value = false
      }
    }
  }

  async function createApplication(
    payload: CreateApplicationRequest,
  ): Promise<ApplicationResponse> {
    const created = await applicationsApi.createApplication(payload)
    items.value = [{ ...created, api_key: null }, ...items.value]
    return created
  }

  async function updateApplication(
    id: string,
    payload: UpdateApplicationRequest,
  ): Promise<ApplicationResponse> {
    const updated = await applicationsApi.updateApplication(id, payload)
    items.value = items.value.map((item) => (item.id === id ? updated : item))
    return updated
  }

  async function deleteApplication(id: string): Promise<void> {
    await applicationsApi.deleteApplication(id)
    items.value = items.value.filter((item) => item.id !== id)
  }

  return {
    items,
    loading,
    error,
    fetchApplications,
    createApplication,
    updateApplication,
    deleteApplication,
  }
})
