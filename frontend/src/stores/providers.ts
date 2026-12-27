import { ref } from 'vue'
import { defineStore } from 'pinia'

import { getErrorMessage } from '@/api/client'
import * as api from '@/api/providers'
import type {
  CreateProviderRequest,
  ProviderResponse,
  ProviderTestResponse,
  TestProviderRequest,
  UpdateProviderRequest,
} from '@/api/types'

export const useProviderStore = defineStore('providers', () => {
  const items = ref<ProviderResponse[]>([])
  const loading = ref(false)
  const error = ref<string | null>(null)
  let requestSequence = 0

  async function fetchProviders(): Promise<void> {
    const sequence = ++requestSequence
    loading.value = true
    error.value = null
    try {
      const response = await api.listProviders()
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

  async function createProvider(payload: CreateProviderRequest): Promise<ProviderResponse> {
    const created = await api.createProvider(payload)
    items.value = [created, ...items.value]
    return created
  }

  async function updateProvider(id: string, payload: UpdateProviderRequest): Promise<ProviderResponse> {
    const updated = await api.updateProvider(id, payload)
    items.value = items.value.map((item) => (item.id === id ? updated : item))
    return updated
  }

  async function deleteProvider(id: string): Promise<void> {
    await api.deleteProvider(id)
    items.value = items.value.filter((item) => item.id !== id)
  }

  async function testProvider(id: string): Promise<ProviderTestResponse> {
    return api.testProvider(id)
  }

  async function testProviderDraft(payload: TestProviderRequest): Promise<ProviderTestResponse> {
    return api.testProviderDraft(payload)
  }

  return {
    items,
    loading,
    error,
    fetchProviders,
    createProvider,
    updateProvider,
    deleteProvider,
    testProvider,
    testProviderDraft,
  }
})
