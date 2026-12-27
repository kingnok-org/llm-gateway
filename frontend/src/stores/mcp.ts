import { ref } from 'vue'
import { defineStore } from 'pinia'

import { getErrorMessage } from '@/api/client'
import * as api from '@/api/mcp'
import type {
  CallMcpToolRequest,
  CreateMcpServerRequest,
  McpServerResponse,
  McpServerTestResponse,
  McpToolCallResponse,
  McpToolListResponse,
  TestMcpServerRequest,
  UpdateMcpServerRequest,
} from '@/api/types'

export const useMcpStore = defineStore('mcp', () => {
  const items = ref<McpServerResponse[]>([])
  const tools = ref<McpToolListResponse['items']>([])
  const loading = ref(false)
  const toolsLoading = ref(false)
  const error = ref<string | null>(null)
  const toolsError = ref<string | null>(null)
  let serversSequence = 0
  let toolsSequence = 0

  async function fetchServers(): Promise<void> {
    const sequence = ++serversSequence
    loading.value = true
    error.value = null
    try {
      const response = await api.listMcpServers()
      if (sequence !== serversSequence) {
        return
      }
      items.value = response.items
    } catch (caught: unknown) {
      if (sequence !== serversSequence) {
        return
      }
      error.value = getErrorMessage(caught)
    } finally {
      if (sequence === serversSequence) {
        loading.value = false
      }
    }
  }

  async function fetchTools(serverId?: string): Promise<void> {
    const sequence = ++toolsSequence
    toolsLoading.value = true
    toolsError.value = null
    try {
      const response = await api.listMcpTools(serverId)
      if (sequence !== toolsSequence) {
        return
      }
      tools.value = response.items
    } catch (caught: unknown) {
      if (sequence !== toolsSequence) {
        return
      }
      toolsError.value = getErrorMessage(caught)
    } finally {
      if (sequence === toolsSequence) {
        toolsLoading.value = false
      }
    }
  }

  async function refreshAll(serverId?: string): Promise<void> {
    await Promise.all([fetchServers(), fetchTools(serverId)])
  }

  async function createServer(payload: CreateMcpServerRequest): Promise<McpServerResponse> {
    const created = await api.createMcpServer(payload)
    items.value = [created, ...items.value.filter((item) => item.id !== created.id)]
    return created
  }

  async function updateServer(
    id: string,
    payload: UpdateMcpServerRequest,
  ): Promise<McpServerResponse> {
    const updated = await api.updateMcpServer(id, payload)
    items.value = items.value.map((item) => (item.id === id ? updated : item))
    return updated
  }

  async function deleteServer(id: string): Promise<void> {
    await api.deleteMcpServer(id)
    items.value = items.value.filter((item) => item.id !== id)
    tools.value = tools.value.filter((tool) => tool.server_id !== id)
  }

  async function refreshServerTools(id: string): Promise<McpServerResponse> {
    const updated = await api.refreshMcpServerTools(id)
    items.value = items.value.map((item) => (item.id === id ? updated : item))
    return updated
  }

  async function testServer(id: string): Promise<McpServerTestResponse> {
    return api.testMcpServer(id)
  }

  async function testServerDraft(payload: TestMcpServerRequest): Promise<McpServerTestResponse> {
    return api.testMcpServerDraft(payload)
  }

  async function callServerTool(
    id: string,
    payload: CallMcpToolRequest,
  ): Promise<McpToolCallResponse> {
    return api.callMcpServerTool(id, payload)
  }

  return {
    items,
    tools,
    loading,
    toolsLoading,
    error,
    toolsError,
    fetchServers,
    fetchTools,
    refreshAll,
    createServer,
    updateServer,
    deleteServer,
    refreshServerTools,
    testServer,
    testServerDraft,
    callServerTool,
  }
})
