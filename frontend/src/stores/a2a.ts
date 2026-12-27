import { ref } from 'vue'
import { defineStore } from 'pinia'

import { getErrorMessage } from '@/api/client'
import * as api from '@/api/a2a'
import type { A2aAgentResponse, A2aRegistryStatusResponse } from '@/api/types'

export const useA2aStore = defineStore('a2a', () => {
  const items = ref<A2aAgentResponse[]>([])
  const status = ref<A2aRegistryStatusResponse | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)
  let sequence = 0

  async function refreshAll(): Promise<void> {
    const current = ++sequence
    loading.value = true
    error.value = null
    try {
      const [agents, registryStatus] = await Promise.all([api.listA2aAgents(), api.getA2aStatus()])
      if (current !== sequence) {
        return
      }
      items.value = agents.items
      status.value = registryStatus
    } catch (caught: unknown) {
      if (current !== sequence) {
        return
      }
      error.value = getErrorMessage(caught)
    } finally {
      if (current === sequence) {
        loading.value = false
      }
    }
  }

  async function deleteAgent(url: string): Promise<void> {
    await api.deleteA2aAgent(url)
    const removed = items.value.find((item) => item.card.url === url)
    items.value = items.value.filter((item) => item.card.url !== url)
    if (removed && status.value) {
      status.value = {
        ...status.value,
        total: Math.max(0, status.value.total - 1),
        online: removed.online ? Math.max(0, status.value.online - 1) : status.value.online,
        offline: removed.online ? status.value.offline : Math.max(0, status.value.offline - 1),
      }
    }
  }

  return {
    items,
    status,
    loading,
    error,
    refreshAll,
    deleteAgent,
  }
})
