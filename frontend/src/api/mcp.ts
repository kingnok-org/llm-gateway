import { http } from './client'
import type {
  CallMcpToolRequest,
  CreateMcpServerRequest,
  McpServerListResponse,
  McpServerPublicListResponse,
  McpServerResponse,
  McpServerTestResponse,
  McpToolCallResponse,
  McpToolListResponse,
  TestMcpServerRequest,
  UpdateMcpServerRequest,
} from './types'

/** List all registered MCP servers (admin view, including disabled ones). */
export async function listMcpServers(): Promise<McpServerListResponse> {
  const response = await http.get<McpServerListResponse>('/api/v1/mcp/servers')
  return response.data
}

/** Fetch one registered MCP server by id. */
export async function getMcpServer(id: string): Promise<McpServerResponse> {
  const response = await http.get<McpServerResponse>(
    `/api/v1/mcp/servers/${encodeURIComponent(id)}`,
  )
  return response.data
}

/** Register a new MCP server. The gateway attempts tool discovery immediately. */
export async function createMcpServer(
  payload: CreateMcpServerRequest,
): Promise<McpServerResponse> {
  const response = await http.post<McpServerResponse>('/api/v1/mcp/servers', payload)
  return response.data
}

/** Replace an MCP server's mutable fields. Omitting `auth_token` keeps the stored token. */
export async function updateMcpServer(
  id: string,
  payload: UpdateMcpServerRequest,
): Promise<McpServerResponse> {
  const response = await http.put<McpServerResponse>(
    `/api/v1/mcp/servers/${encodeURIComponent(id)}`,
    payload,
  )
  return response.data
}

/** Delete an MCP server registration. */
export async function deleteMcpServer(id: string): Promise<void> {
  await http.delete(`/api/v1/mcp/servers/${encodeURIComponent(id)}`)
}

/** Re-discover tools from the upstream MCP server and persist them. */
export async function refreshMcpServerTools(id: string): Promise<McpServerResponse> {
  const response = await http.post<McpServerResponse>(
    `/api/v1/mcp/servers/${encodeURIComponent(id)}/refresh`,
  )
  return response.data
}

/** Test connectivity to a registered MCP server using its stored configuration. */
export async function testMcpServer(id: string): Promise<McpServerTestResponse> {
  const response = await http.post<McpServerTestResponse>(
    `/api/v1/mcp/servers/${encodeURIComponent(id)}/test`,
  )
  return response.data
}

/** Test an unsaved MCP server configuration; stored token is reused when omitted. */
export async function testMcpServerDraft(
  payload: TestMcpServerRequest,
): Promise<McpServerTestResponse> {
  const response = await http.post<McpServerTestResponse>('/api/v1/mcp/test', payload)
  return response.data
}

/**
 * Test-call a tool on a registered MCP server. The gateway attaches the stored
 * endpoint and bearer token (when configured) to the upstream request.
 */
export async function callMcpServerTool(
  id: string,
  payload: CallMcpToolRequest,
): Promise<McpToolCallResponse> {
  const response = await http.post<McpToolCallResponse>(
    `/api/v1/mcp/servers/${encodeURIComponent(id)}/tools/call`,
    payload,
  )
  return response.data
}

/** List discovered tools across registered MCP servers (admin view). */
export async function listMcpTools(serverId?: string): Promise<McpToolListResponse> {
  const response = await http.get<McpToolListResponse>('/api/v1/mcp/tools', {
    params: serverId ? { server_id: serverId } : undefined,
  })
  return response.data
}

/** List enabled MCP servers visible to gateway API key holders (data plane). */
export async function listPublicMcpServers(): Promise<McpServerPublicListResponse> {
  const response = await http.get<McpServerPublicListResponse>('/v1/mcp/servers')
  return response.data
}

/** List enabled MCP tools visible to gateway API key holders (data plane). */
export async function listPublicMcpTools(serverId?: string): Promise<McpToolListResponse> {
  const response = await http.get<McpToolListResponse>('/v1/mcp/tools', {
    params: serverId ? { server_id: serverId } : undefined,
  })
  return response.data
}
