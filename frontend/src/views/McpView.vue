<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ElMessage, ElMessageBox, ElNotification } from 'element-plus'
import {
  CircleCheck,
  Clock,
  Connection,
  Cpu,
  Delete,
  EditPen,
  Link,
  Plus,
  Refresh,
  Search,
  WarningFilled,
} from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type { McpServerResponse, McpToolView } from '@/api/types'
import McpServerDetailDialog from '@/components/McpServerDetailDialog.vue'
import McpServerDialog from '@/components/McpServerDialog.vue'
import { useAdminStore } from '@/stores/admin'
import { useMcpStore } from '@/stores/mcp'
import { formatDateTime, formatShortDateTime } from '@/utils/format'

type StatusFilter = 'all' | 'enabled' | 'disabled'

interface FilterOption {
  value: StatusFilter
  label: string
}

interface ToolFlags {
  readOnly: boolean
  destructive: boolean
}

const FILTER_OPTIONS: readonly FilterOption[] = [
  { value: 'all', label: '全部' },
  { value: 'enabled', label: '已启用' },
  { value: 'disabled', label: '已停用' },
]

const PAGE_SIZES: number[] = [10, 20, 50]

const store = useMcpStore()
const admin = useAdminStore()

const query = ref('')
const statusFilter = ref<StatusFilter>('all')
const dialogVisible = ref(false)
const editingServer = ref<McpServerResponse | null>(null)
const detailVisible = ref(false)
const detailServerId = ref<string | null>(null)
const detailToolName = ref<string | null>(null)
const testingId = ref<string | null>(null)
const refreshingId = ref<string | null>(null)
const togglingId = ref<string | null>(null)
const deletingId = ref<string | null>(null)

const toolQuery = ref('')
const toolServerFilter = ref('all')
const serverPage = ref(1)
const serverPageSize = ref(10)
const toolPage = ref(1)
const toolPageSize = ref(10)

const detailServer = computed(
  () => store.items.find((item) => item.id === detailServerId.value) ?? null,
)

const totalCount = computed(() => store.items.length)
const enabledCount = computed(() => store.items.filter((item) => item.enabled).length)
const disabledCount = computed(() => totalCount.value - enabledCount.value)
const toolCount = computed(() =>
  store.items.reduce((count, server) => count + server.tools.length, 0),
)
const lastRefreshed = computed(() => {
  let latest = 0
  for (const server of store.items) {
    if (!server.tools_refreshed_at) {
      continue
    }
    const timestamp = Date.parse(server.tools_refreshed_at)
    if (!Number.isNaN(timestamp) && timestamp > latest) {
      latest = timestamp
    }
  }
  return latest > 0 ? new Date(latest).toISOString() : ''
})
const lastRefreshedText = computed(() =>
  lastRefreshed.value ? formatShortDateTime(lastRefreshed.value) : '暂无',
)

const filterCounts = computed<Record<StatusFilter, number>>(() => ({
  all: totalCount.value,
  enabled: enabledCount.value,
  disabled: disabledCount.value,
}))

const filteredServers = computed<McpServerResponse[]>(() => {
  const keyword = query.value.trim().toLowerCase()
  return store.items.filter((server) => {
    if (statusFilter.value === 'enabled' && !server.enabled) {
      return false
    }
    if (statusFilter.value === 'disabled' && server.enabled) {
      return false
    }
    if (!keyword) {
      return true
    }
    const haystack = [
      server.name,
      server.description,
      server.url,
      ...server.tools.flatMap((tool) => [tool.name, tool.title ?? '']),
    ]
      .join(' ')
      .toLowerCase()
    return haystack.includes(keyword)
  })
})

const isFiltering = computed(() => query.value.trim().length > 0 || statusFilter.value !== 'all')
const showSkeleton = computed(() => store.loading && store.items.length === 0)

const serverTotal = computed(() => filteredServers.value.length)
const serverPageCount = computed(() =>
  Math.max(1, Math.ceil(serverTotal.value / serverPageSize.value)),
)
const pagedServers = computed<McpServerResponse[]>(() => {
  const start = (serverPage.value - 1) * serverPageSize.value
  return filteredServers.value.slice(start, start + serverPageSize.value)
})

const filteredTools = computed<McpToolView[]>(() => {
  const keyword = toolQuery.value.trim().toLowerCase()
  return store.tools.filter((tool) => {
    if (toolServerFilter.value !== 'all' && tool.server_id !== toolServerFilter.value) {
      return false
    }
    if (!keyword) {
      return true
    }
    const haystack = [
      tool.exposed_name,
      tool.name,
      tool.server_name,
      tool.title ?? '',
      tool.description,
    ]
      .join(' ')
      .toLowerCase()
    return haystack.includes(keyword)
  })
})

const isToolFiltering = computed(
  () => toolQuery.value.trim().length > 0 || toolServerFilter.value !== 'all',
)
const toolTotal = computed(() => filteredTools.value.length)
const toolPageCount = computed(() => Math.max(1, Math.ceil(toolTotal.value / toolPageSize.value)))
const pagedTools = computed<McpToolView[]>(() => {
  const start = (toolPage.value - 1) * toolPageSize.value
  return filteredTools.value.slice(start, start + toolPageSize.value)
})

watch([query, statusFilter, serverPageSize], () => {
  serverPage.value = 1
})

watch([toolQuery, toolServerFilter, toolPageSize], () => {
  toolPage.value = 1
})

watch(serverPageCount, (count) => {
  if (serverPage.value > count) {
    serverPage.value = count
  }
})

watch(toolPageCount, (count) => {
  if (toolPage.value > count) {
    toolPage.value = count
  }
})

function clearFilters(): void {
  query.value = ''
  statusFilter.value = 'all'
}

function clearToolFilters(): void {
  toolQuery.value = ''
  toolServerFilter.value = 'all'
}

async function handleRefresh(): Promise<void> {
  await store.refreshAll()
}

function openCreate(): void {
  editingServer.value = null
  dialogVisible.value = true
}

function openEdit(server: McpServerResponse): void {
  editingServer.value = server
  dialogVisible.value = true
}

function openDetail(server: McpServerResponse): void {
  detailToolName.value = null
  detailServerId.value = server.id
  detailVisible.value = true
}

function handleRowClick(row: McpServerResponse): void {
  openDetail(row)
}

function handleToolRowClick(tool: McpToolView): void {
  detailToolName.value = tool.name
  detailServerId.value = tool.server_id
  detailVisible.value = true
}

async function handleSaved(): Promise<void> {
  await store.fetchTools()
}

async function handleToggle(
  server: McpServerResponse,
  value: string | number | boolean,
): Promise<void> {
  if (typeof value !== 'boolean' || togglingId.value !== null) {
    return
  }
  togglingId.value = server.id
  try {
    const updated = await store.updateServer(server.id, {
      name: server.name,
      description: server.description,
      url: server.url,
      enabled: value,
      timeout_secs: server.timeout_secs,
    })
    ElMessage.success(
      updated.enabled
        ? `已启用「${updated.name}」，数据面即可发现其 MCP 工具`
        : `已停用「${updated.name}」，已从数据面目录隐藏`,
    )
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    togglingId.value = null
  }
}

async function handleTest(server: McpServerResponse): Promise<void> {
  if (testingId.value !== null) {
    return
  }
  testingId.value = server.id
  try {
    const result = await store.testServer(server.id)
    const detail = `${result.message} · 耗时 ${result.latency_ms} ms`
    if (result.ok) {
      ElNotification({
        title: `MCP 连接成功 · ${server.name}`,
        message: `${detail}，发现 ${result.tool_count} 个工具`,
        type: 'success',
        duration: 4500,
        position: 'top-right',
      })
    } else {
      ElNotification({
        title: `MCP 连接失败 · ${server.name}`,
        message: detail,
        type: 'warning',
        duration: 6500,
        position: 'top-right',
      })
    }
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    testingId.value = null
  }
}

async function handleRefreshTools(server: McpServerResponse): Promise<void> {
  if (refreshingId.value !== null) {
    return
  }
  refreshingId.value = server.id
  try {
    const updated = await store.refreshServerTools(server.id)
    await store.fetchTools()
    ElMessage.success(`已从「${updated.name}」重新发现 ${updated.tools.length} 个 MCP 工具`)
    store.error = null
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    refreshingId.value = null
  }
}

async function handleDelete(server: McpServerResponse): Promise<void> {
  if (deletingId.value !== null) {
    return
  }
  try {
    await ElMessageBox.confirm(
      `删除「${server.name}」后，通过统一 MCP 端点调用其工具的请求将立即失败，且操作无法恢复。`,
      '删除 MCP 服务',
      {
        confirmButtonText: '确认删除',
        cancelButtonText: '取消',
        type: 'warning',
        confirmButtonClass: 'el-button--danger',
      },
    )
  } catch {
    return
  }

  deletingId.value = server.id
  try {
    await store.deleteServer(server.id)
    if (toolServerFilter.value === server.id) {
      toolServerFilter.value = 'all'
    }
    ElMessage.success(`已删除「${server.name}」`)
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    deletingId.value = null
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function toolFlags(annotations: unknown): ToolFlags {
  if (!isRecord(annotations)) {
    return { readOnly: false, destructive: false }
  }
  return {
    readOnly: annotations.readOnlyHint === true,
    destructive: annotations.destructiveHint === true,
  }
}

function annotationBadges(annotations: unknown): string[] {
  const flags = toolFlags(annotations)
  const result: string[] = []
  if (flags.readOnly) {
    result.push('只读')
  }
  if (flags.destructive) {
    result.push('破坏性')
  }
  return result
}

function schemaPropertyCount(schema: unknown): number {
  if (!isRecord(schema) || !isRecord(schema.properties)) {
    return 0
  }
  return Object.keys(schema.properties).length
}

function schemaRequiredCount(schema: unknown): number {
  if (!isRecord(schema) || !Array.isArray(schema.required)) {
    return 0
  }
  return schema.required.length
}

function formatSchema(value: unknown): string {
  try {
    return JSON.stringify(value, null, 2) ?? '{}'
  } catch {
    return '{}'
  }
}

onMounted(() => {
  void store.refreshAll()
})

watch(
  () => admin.token,
  () => {
    void store.refreshAll()
  },
)
</script>

<template>
  <div class="dir-page">
    <section class="dir-head">
      <div class="dir-head__text">
        <div class="dir-eyebrow">
          <span class="dir-eyebrow__dot" />
          MCP UNIFIED REGISTRY
        </div>
        <h1>MCP 服务</h1>
        <p>
          像 LiteLLM 一样统一登记提供 MCP 的服务：填写上游 Streamable HTTP
          端点后，网关自动完成 <code>initialize</code> 握手并发现
          <code>tools/list</code> 工具。其他用户可凭网关 API Key 通过
          <code>/v1/mcp/servers</code>、<code>/v1/mcp/tools</code> 和统一端点
          <code>/v1/mcp</code> 查看与调用已启用的 MCP 工具。
        </p>
      </div>
      <div class="dir-head__actions">
        <el-button :icon="Refresh" :loading="store.loading" @click="handleRefresh">刷新</el-button>
        <el-button type="primary" :icon="Plus" @click="openCreate">登记 MCP 服务</el-button>
      </div>
    </section>

    <section class="dir-stats" aria-label="MCP 服务概览">
      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--indigo">
          <el-icon :size="20"><Connection /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">MCP 服务总数</span>
          <strong class="dir-stat-value">{{ totalCount }}</strong>
          <span class="dir-stat-hint">已登记的上游 MCP 服务</span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--emerald">
          <el-icon :size="20"><CircleCheck /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">已启用</span>
          <strong class="dir-stat-value">{{ enabledCount }}</strong>
          <span class="dir-stat-hint">
            {{ disabledCount > 0 ? `${disabledCount} 个已停用` : '全部 MCP 服务均对数据面可见' }}
          </span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--sky">
          <el-icon :size="20"><Cpu /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">已发现工具</span>
          <strong class="dir-stat-value">{{ toolCount }}</strong>
          <span class="dir-stat-hint">数据面按 <code>服务名__工具名</code> 暴露</span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--amber">
          <el-icon :size="20"><Clock /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">最近发现</span>
          <strong class="dir-stat-value dir-stat-value--time">{{ lastRefreshedText }}</strong>
          <span class="dir-stat-hint">最近一次成功拉取 tools/list 的时间</span>
        </div>
      </article>
    </section>

    <section class="dir-panel">
      <div class="dir-toolbar">
        <div class="dir-toolbar-left">
          <el-input
            v-model="query"
            class="dir-search"
            placeholder="搜索服务名称、描述、端点或工具名"
            clearable
            :prefix-icon="Search"
          />
          <div class="dir-filter-pills" role="group" aria-label="按状态筛选">
            <button
              v-for="option in FILTER_OPTIONS"
              :key="option.value"
              type="button"
              class="dir-filter-pill"
              :class="{ 'is-active': statusFilter === option.value }"
              :aria-pressed="statusFilter === option.value"
              @click="statusFilter = option.value"
            >
              {{ option.label }}
              <span>{{ filterCounts[option.value] }}</span>
            </button>
          </div>
        </div>
        <span class="dir-result-count">
          显示 {{ filteredServers.length }} / {{ totalCount }} 个 MCP 服务
        </span>
      </div>

      <div v-if="store.error && store.items.length > 0" class="dir-inline-error" role="alert">
        <el-icon :size="17"><WarningFilled /></el-icon>
        <span>{{ store.error }}</span>
        <div class="dir-inline-error__actions">
          <el-button size="small" @click="handleRefresh">重试</el-button>
          <el-button size="small" text type="primary" @click="admin.openTokenDialog()">
            设置令牌
          </el-button>
        </div>
      </div>

      <div v-if="showSkeleton" class="dir-skeleton" aria-label="正在加载 MCP 服务列表" aria-busy="true">
        <div v-for="index in 4" :key="index" class="dir-skeleton-row">
          <span class="dir-skeleton-block dir-skeleton-avatar" />
          <div class="dir-skeleton-lines">
            <span class="dir-skeleton-block dir-skeleton-line dir-skeleton-line--title" />
            <span class="dir-skeleton-block dir-skeleton-line dir-skeleton-line--sub" />
          </div>
          <span class="dir-skeleton-block dir-skeleton-pill" />
          <span class="dir-skeleton-block dir-skeleton-pill dir-skeleton-pill--short" />
          <span class="dir-skeleton-block dir-skeleton-pill dir-skeleton-pill--tiny" />
        </div>
      </div>

      <div v-else-if="store.error && store.items.length === 0" class="dir-state">
        <span class="dir-state-icon dir-state-icon--error">
          <el-icon :size="28"><WarningFilled /></el-icon>
        </span>
        <h2>无法加载 MCP 服务列表</h2>
        <p>{{ store.error }}</p>
        <div class="dir-state-actions">
          <el-button type="primary" :icon="Refresh" :loading="store.loading" @click="handleRefresh">
            重新加载
          </el-button>
          <el-button @click="admin.openTokenDialog()">设置管理员令牌</el-button>
        </div>
      </div>

      <div v-else-if="store.items.length === 0" class="dir-state">
        <span class="dir-state-icon dir-state-icon--brand">
          <el-icon :size="28"><Connection /></el-icon>
        </span>
        <h2>还没有登记任何 MCP 服务</h2>
        <p>
          登记一个提供 MCP 服务的上游端点（例如文档检索、代码仓库、工单系统）后，网关会自动发现并聚合其工具，
          供其他用户通过统一 MCP 目录查看和调用。
        </p>
        <div class="dir-state-actions">
          <el-button type="primary" :icon="Plus" @click="openCreate">登记第一个 MCP 服务</el-button>
        </div>
      </div>

      <div v-else-if="filteredServers.length === 0" class="dir-state dir-state--compact">
        <span class="dir-state-icon dir-state-icon--muted">
          <el-icon :size="26"><Search /></el-icon>
        </span>
        <h2>没有匹配的 MCP 服务</h2>
        <p>没有找到符合当前搜索词或状态筛选条件的 MCP 服务。</p>
        <div class="dir-state-actions">
          <el-button :disabled="!isFiltering" @click="clearFilters">清除筛选条件</el-button>
        </div>
      </div>

      <el-table
        v-else
        v-loading="store.loading"
        :data="pagedServers"
        row-key="id"
        class="dir-table mcp-server-table"
        table-layout="fixed"
        @row-click="handleRowClick"
      >
        <el-table-column label="MCP 服务" min-width="210">
          <template #default="{ row }">
            <div class="dir-entity-cell">
              <span class="dir-avatar dir-avatar--sky">
                <el-icon :size="18"><Connection /></el-icon>
              </span>
              <div class="dir-entity-text">
                <div class="dir-name-line">
                  <button
                    type="button"
                    class="mcp-server-name"
                    title="点击查看 MCP 服务详情、工具参数表单与调用测试"
                    @click.stop="openDetail(row)"
                  >
                    {{ row.name }}
                  </button>
                </div>
                <span class="dir-subtext" :title="row.description">
                  {{ row.description || '暂无描述' }}
                </span>
              </div>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="MCP 端点 URL" min-width="200">
          <template #default="{ row }">
            <span class="mcp-endpoint" :title="row.url">
              <el-icon :size="12"><Link /></el-icon>
              <span>{{ row.url }}</span>
            </span>
          </template>
        </el-table-column>

        <el-table-column label="工具" min-width="112">
          <template #default="{ row }">
            <div class="mcp-tools-cell">
              <el-popover
                v-if="row.tools.length > 0"
                placement="bottom-start"
                trigger="hover"
                :width="360"
                :show-after="120"
                popper-class="mcp-tools-popover"
              >
                <template #reference>
                  <span class="mcp-tool-count" title="点击查看该 MCP 服务的工具详情与测试">
                    {{ row.tools.length }} 个工具
                  </span>
                </template>
                <div class="tools-popover">
                  <div class="tools-popover__head">
                    <strong>{{ row.name }} 的工具</strong>
                    <span>数据面前缀：{{ row.name }}__</span>
                  </div>
                  <ul class="tools-popover__list">
                    <li v-for="tool in row.tools" :key="tool.name">
                      <div class="tools-popover__name">
                        <strong>{{ tool.name }}</strong>
                        <small v-if="tool.title">{{ tool.title }}</small>
                        <em v-for="badge in annotationBadges(tool.annotations)" :key="badge">
                          {{ badge }}
                        </em>
                      </div>
                      <p>{{ tool.description || '暂无描述' }}</p>
                    </li>
                  </ul>
                </div>
              </el-popover>
              <span v-else class="dir-muted-pill">未发现</span>
              <span v-if="row.tools_refreshed_at" class="dir-subtext">
                {{ formatShortDateTime(row.tools_refreshed_at) }}
              </span>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="访问令牌" width="128">
          <template #default="{ row }">
            <span
              v-if="row.auth_token_masked"
              class="mcp-masked-token"
              title="已加密存储，仅显示脱敏提示"
            >
              {{ row.auth_token_masked }}
            </span>
            <span v-else class="dir-muted-pill">未设置</span>
          </template>
        </el-table-column>

        <el-table-column label="超时" width="64" align="center">
          <template #default="{ row }">
            <span class="mcp-timeout">{{ row.timeout_secs }}s</span>
          </template>
        </el-table-column>

        <el-table-column label="状态" width="76" align="center">
          <template #default="{ row }">
            <div @click.stop>
              <el-switch
                :model-value="row.enabled"
                :loading="togglingId === row.id"
                :disabled="togglingId !== null && togglingId !== row.id"
                :aria-label="`${row.enabled ? '停用' : '启用'} ${row.name}`"
                @change="(value) => handleToggle(row, value)"
              />
            </div>
          </template>
        </el-table-column>

        <el-table-column label="更新时间" width="138">
          <template #default="{ row }">
            <span class="dir-updated">{{ formatDateTime(row.updated_at) }}</span>
          </template>
        </el-table-column>

        <el-table-column label="操作" width="236" align="right">
          <template #default="{ row }">
            <div class="dir-actions" @click.stop>
              <el-button
                link
                type="primary"
                size="small"
                :icon="Connection"
                :loading="testingId === row.id"
                :disabled="testingId !== null && testingId !== row.id"
                @click="handleTest(row)"
              >
                测试
              </el-button>
              <el-button
                link
                type="primary"
                size="small"
                :icon="Refresh"
                :loading="refreshingId === row.id"
                :disabled="refreshingId !== null && refreshingId !== row.id"
                @click="handleRefreshTools(row)"
              >
                刷新
              </el-button>
              <el-button link type="primary" size="small" :icon="EditPen" @click="openEdit(row)">
                编辑
              </el-button>
              <el-button
                link
                type="danger"
                size="small"
                :icon="Delete"
                :loading="deletingId === row.id"
                :disabled="deletingId !== null && deletingId !== row.id"
                @click="handleDelete(row)"
              >
                删除
              </el-button>
            </div>
          </template>
        </el-table-column>
      </el-table>

      <div v-if="filteredServers.length > 0" class="mcp-pagination">
        <el-pagination
          v-model:current-page="serverPage"
          v-model:page-size="serverPageSize"
          :page-sizes="PAGE_SIZES"
          :total="serverTotal"
          layout="total, sizes, prev, pager, next"
          background
        />
      </div>
    </section>

    <section class="dir-panel">
      <div class="dir-toolbar mcp-catalog-toolbar">
        <div class="dir-toolbar-left">
          <div class="mcp-catalog-title">
            <span class="dir-stat-icon dir-stat-icon--sky mcp-catalog-icon">
              <el-icon :size="17"><Cpu /></el-icon>
            </span>
            <div>
              <strong>MCP 工具目录</strong>
              <small>汇总所有已登记 MCP 服务通过 tools/list 发现的工具</small>
            </div>
          </div>
          <el-input
            v-model="toolQuery"
            class="dir-search"
            placeholder="搜索工具名、暴露名称、服务名或描述"
            clearable
            :prefix-icon="Search"
          />
          <el-select
            v-model="toolServerFilter"
            class="mcp-server-filter"
            placeholder="全部 MCP 服务"
            aria-label="按 MCP 服务筛选工具"
            filterable
            no-match-text="没有匹配的 MCP 服务"
          >
            <el-option label="全部 MCP 服务" value="all" />
            <el-option
              v-for="server in store.items"
              :key="server.id"
              :label="`${server.name}（${server.tools.length} 个工具）`"
              :value="server.id"
            />
          </el-select>
        </div>
        <span class="dir-result-count">
          显示 {{ filteredTools.length }} / {{ store.tools.length }} 个工具
        </span>
      </div>

      <div v-if="store.toolsError && store.tools.length > 0" class="dir-inline-error" role="alert">
        <el-icon :size="17"><WarningFilled /></el-icon>
        <span>{{ store.toolsError }}</span>
        <div class="dir-inline-error__actions">
          <el-button size="small" @click="store.fetchTools()">重试</el-button>
        </div>
      </div>

      <div v-if="store.toolsLoading && store.tools.length === 0" class="mcp-tools-loading">
        <el-icon class="is-loading" :size="18"><Refresh /></el-icon>
        <span>正在加载 MCP 工具目录...</span>
      </div>

      <div v-else-if="store.toolsError && store.tools.length === 0" class="dir-state dir-state--compact">
        <span class="dir-state-icon dir-state-icon--error">
          <el-icon :size="26"><WarningFilled /></el-icon>
        </span>
        <h2>无法加载 MCP 工具目录</h2>
        <p>{{ store.toolsError }}</p>
        <div class="dir-state-actions">
          <el-button type="primary" :icon="Refresh" :loading="store.toolsLoading" @click="store.fetchTools()">
            重新加载
          </el-button>
        </div>
      </div>

      <div v-else-if="store.tools.length === 0" class="dir-state dir-state--compact">
        <span class="dir-state-icon dir-state-icon--brand">
          <el-icon :size="26"><Cpu /></el-icon>
        </span>
        <h2>尚未发现任何 MCP 工具</h2>
        <p>
          登记 MCP 服务后网关会自动调用 <code>initialize</code> 与
          <code>tools/list</code>；若上游暂时不可用，可在服务列表中点击「刷新」重试。
        </p>
      </div>

      <div v-else-if="filteredTools.length === 0" class="dir-state dir-state--compact">
        <span class="dir-state-icon dir-state-icon--muted">
          <el-icon :size="26"><Search /></el-icon>
        </span>
        <h2>没有匹配的 MCP 工具</h2>
        <p>没有找到符合当前搜索词或 MCP 服务筛选条件的工具。</p>
        <div class="dir-state-actions">
          <el-button :disabled="!isToolFiltering" @click="clearToolFilters">清除筛选条件</el-button>
        </div>
      </div>

      <el-table
        v-else
        v-loading="store.toolsLoading"
        :data="pagedTools"
        row-key="exposed_name"
        class="dir-table mcp-tool-table"
        table-layout="fixed"
        @row-click="handleToolRowClick"
      >
        <el-table-column label="暴露工具名" min-width="230">
          <template #default="{ row }">
            <div class="mcp-tool-cell">
              <div class="mcp-tool-name-line">
                <code
                  class="mcp-tool-exposed"
                  :title="`点击打开 ${row.server_name} 的 MCP 测试并选择 ${row.name}`"
                >
                  {{ row.exposed_name }}
                </code>
                <span
                  v-for="badge in annotationBadges(row.annotations)"
                  :key="badge"
                  class="mcp-annotation-tag"
                  :class="{ 'is-warning': badge === '破坏性' }"
                >
                  {{ badge }}
                </span>
              </div>
              <span v-if="row.title" class="dir-subtext">{{ row.title }}</span>
              <span v-else class="dir-subtext">上游工具名：{{ row.name }}</span>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="所属 MCP 服务" min-width="140">
          <template #default="{ row }">
            <span class="dir-role-tag">{{ row.server_name }}</span>
          </template>
        </el-table-column>

        <el-table-column label="描述" min-width="260">
          <template #default="{ row }">
            <span class="mcp-tool-description" :title="row.description">
              {{ row.description || '暂无描述' }}
            </span>
          </template>
        </el-table-column>

        <el-table-column label="输入参数" width="132" align="center">
          <template #default="{ row }">
            <el-popover
              placement="left"
              trigger="click"
              :width="420"
              popper-class="mcp-schema-popover"
            >
              <template #reference>
                <button
                  type="button"
                  class="mcp-schema-button"
                  title="查看 JSON Schema（不会打开测试弹框）"
                  @click.stop
                >
                  {{ schemaPropertyCount(row.input_schema) }} 个参数
                  <small v-if="schemaRequiredCount(row.input_schema) > 0">
                    必填 {{ schemaRequiredCount(row.input_schema) }}
                  </small>
                </button>
              </template>
              <div class="schema-popover">
                <div class="schema-popover__head">
                  <strong>{{ row.exposed_name }}</strong>
                  <span>JSON Schema</span>
                </div>
                <pre>{{ formatSchema(row.input_schema) }}</pre>
              </div>
            </el-popover>
          </template>
        </el-table-column>
      </el-table>

      <div v-if="filteredTools.length > 0" class="mcp-pagination">
        <el-pagination
          v-model:current-page="toolPage"
          v-model:page-size="toolPageSize"
          :page-sizes="PAGE_SIZES"
          :total="toolTotal"
          layout="total, sizes, prev, pager, next"
          background
        />
      </div>
    </section>

    <section class="mcp-guide">
      <div class="mcp-guide__head">
        <span class="dir-stat-icon dir-stat-icon--indigo">
          <el-icon :size="19"><Connection /></el-icon>
        </span>
        <div>
          <strong>通过网关使用 MCP</strong>
          <p>
            其他用户使用任意目录资源生成的网关 API Key（<code>Authorization: Bearer &lt;网关 API Key&gt;</code>）
            即可查看已启用的 MCP 服务与工具，或通过统一 MCP 端点调用工具。
          </p>
        </div>
      </div>
      <div class="mcp-guide__grid">
        <div class="mcp-guide__item">
          <code>GET /v1/mcp/servers</code>
          <span>列出所有已启用的 MCP 服务（不返回上游 URL 与访问令牌）。</span>
        </div>
        <div class="mcp-guide__item">
          <code>GET /v1/mcp/tools</code>
          <span>列出已发现工具，名称按 <code>{服务名}__{工具名}</code> 命名空间暴露。</span>
        </div>
        <div class="mcp-guide__item">
          <code>POST /v1/mcp</code>
          <span>
            统一 Streamable HTTP / JSON-RPC 2.0 端点，支持 <code>initialize</code>、
            <code>ping</code>、<code>tools/list</code> 与 <code>tools/call</code>。
          </span>
        </div>
      </div>
      <pre class="mcp-guide__code">curl -X POST "$GATEWAY_URL/v1/mcp" \
  -H "Authorization: Bearer $GATEWAY_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'</pre>
    </section>

    <section class="dir-footnote">
      <div class="dir-footnote-item">
        <el-icon :size="16"><Connection /></el-icon>
        <span>仅支持 Streamable HTTP（JSON-RPC 2.0 over HTTP POST）的 MCP 上游服务。</span>
      </div>
      <div class="dir-footnote-item">
        <el-icon :size="16"><CircleCheck /></el-icon>
        <span>登记与更新会自动尝试发现工具；停用或删除后数据面立即隐藏对应服务与工具。</span>
      </div>
      <div class="dir-footnote-item">
        <el-icon :size="16"><WarningFilled /></el-icon>
        <span>上游错误会脱敏为中文提示或标准 JSON-RPC 错误，不泄露原始响应体与端点。</span>
      </div>
    </section>

    <McpServerDialog
      v-model="dialogVisible"
      :server="editingServer"
      @saved="handleSaved"
    />
    <McpServerDetailDialog
      v-model="detailVisible"
      :server="detailServer"
      :initial-tool-name="detailToolName"
    />
  </div>
</template>

<style scoped>
.mcp-server-table :deep(.el-table__row),
.mcp-tool-table :deep(.el-table__row) {
  cursor: pointer;
}

.mcp-server-name {
  padding: 0;
  border: 0;
  background: transparent;
  color: #0f172a;
  font-family: inherit;
  font-size: 13px;
  font-weight: 650;
  line-height: 1.4;
  text-align: left;
  cursor: pointer;
  transition: color 0.15s ease;
}

.mcp-server-name:hover,
.mcp-server-name:focus-visible {
  color: #4f46e5;
  text-decoration: underline;
  text-underline-offset: 2px;
}

.mcp-endpoint {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  max-width: 100%;
  min-width: 0;
  font-size: 11.5px;
  color: #64748b;
}

.mcp-endpoint .el-icon {
  flex-shrink: 0;
  color: #94a3b8;
}

.mcp-endpoint span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
}

.mcp-tools-cell {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 3px;
}

.mcp-tool-count {
  display: inline-block;
  padding: 2px 8px;
  border: 1px solid #ccfbf1;
  border-radius: 6px;
  background: #f0fdfa;
  color: #0f766e;
  font-size: 11px;
  font-weight: 600;
  line-height: 1.5;
  white-space: nowrap;
  cursor: pointer;
}

.mcp-tool-count:hover {
  border-color: #99f6e4;
  background: #ccfbf1;
}

:global(.mcp-tools-popover.el-popper) {
  padding: 0;
  border-color: #ccfbf1;
  border-radius: 12px;
  box-shadow: 0 18px 42px -18px rgba(15, 23, 42, 0.35);
}

.tools-popover {
  padding: 12px 13px;
}

.tools-popover__head {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding-bottom: 8px;
  border-bottom: 1px solid #eef2f7;
}

.tools-popover__head strong {
  font-size: 12.5px;
  font-weight: 650;
  color: #0f172a;
}

.tools-popover__head span {
  font-size: 11px;
  color: #94a3b8;
}

.tools-popover__list {
  display: flex;
  flex-direction: column;
  gap: 7px;
  max-height: 280px;
  margin: 9px 0 0;
  padding: 0 2px 0 0;
  overflow-y: auto;
  list-style: none;
}

.tools-popover__list li {
  padding: 7px 9px;
  border: 1px solid #eef2f7;
  border-radius: 8px;
  background: #f8fafc;
}

.tools-popover__name {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 6px;
}

.tools-popover__name strong {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  font-weight: 650;
  color: #0f766e;
}

.tools-popover__name small {
  font-size: 11px;
  color: #64748b;
}

.tools-popover__name em {
  padding: 1px 5px;
  border-radius: 4px;
  background: #e0f2fe;
  color: #0369a1;
  font-size: 9.5px;
  font-style: normal;
  font-weight: 600;
}

.tools-popover__list p {
  margin: 3px 0 0;
  font-size: 11.5px;
  line-height: 1.55;
  color: #64748b;
}

.mcp-masked-token {
  display: inline-block;
  padding: 3px 7px;
  border: 1px solid #e2e8f0;
  border-radius: 6px;
  background: #f8fafc;
  color: #475569;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11px;
  letter-spacing: 0.02em;
  white-space: nowrap;
}

.mcp-timeout {
  display: inline-block;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  color: #475569;
}

.mcp-pagination {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  padding: 12px 16px;
  border-top: 1px solid #eef2f7;
  background: #fff;
}

.mcp-pagination :deep(.el-pagination) {
  flex-wrap: wrap;
  row-gap: 8px;
}

.mcp-catalog-toolbar {
  align-items: flex-end;
  flex-wrap: wrap;
}

.mcp-catalog-title {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-right: 6px;
}

.mcp-catalog-icon {
  width: 34px;
  height: 34px;
  border-radius: 10px;
}

.mcp-catalog-title div {
  display: flex;
  flex-direction: column;
  line-height: 1.35;
}

.mcp-catalog-title strong {
  font-size: 13px;
  font-weight: 650;
  color: #0f172a;
}

.mcp-catalog-title small {
  font-size: 11px;
  color: #94a3b8;
}

.mcp-server-filter {
  width: 220px;
}

.mcp-tools-loading {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 36px 20px;
  font-size: 12.5px;
  color: #64748b;
}

.mcp-tool-cell {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.mcp-tool-name-line {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
  min-width: 0;
}

.mcp-tool-exposed {
  display: inline-block;
  max-width: 100%;
  padding: 2px 7px;
  border: 1px solid #e0e7ff;
  border-radius: 6px;
  background: #eef2ff;
  color: #3730a3;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11px;
  font-weight: 600;
  line-height: 1.5;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.mcp-annotation-tag {
  padding: 1px 5px;
  border-radius: 4px;
  background: #e0f2fe;
  color: #0369a1;
  font-size: 9.5px;
  font-weight: 600;
  white-space: nowrap;
}

.mcp-annotation-tag.is-warning {
  background: #fef3c7;
  color: #b45309;
}

.mcp-tool-description {
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  font-size: 12px;
  line-height: 1.55;
  color: #475569;
}

.mcp-schema-button {
  display: inline-flex;
  flex-direction: column;
  align-items: center;
  gap: 1px;
  padding: 4px 9px;
  border: 1px solid #e2e8f0;
  border-radius: 7px;
  background: #f8fafc;
  color: #475569;
  font-size: 11.5px;
  font-weight: 500;
  line-height: 1.4;
  cursor: pointer;
  transition:
    border-color 0.16s ease,
    background 0.16s ease,
    color 0.16s ease;
}

.mcp-schema-button:hover {
  border-color: #c7d2fe;
  background: #eef2ff;
  color: #3730a3;
}

.mcp-schema-button small {
  font-size: 10px;
  color: #94a3b8;
}

:global(.mcp-schema-popover.el-popper) {
  padding: 0;
  border-color: #e0e7ff;
  border-radius: 12px;
  box-shadow: 0 18px 42px -18px rgba(15, 23, 42, 0.35);
}

.schema-popover {
  padding: 12px 13px;
}

.schema-popover__head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
  padding-bottom: 8px;
  border-bottom: 1px solid #eef2f7;
}

.schema-popover__head strong {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 12px;
  font-weight: 650;
  color: #3730a3;
}

.schema-popover__head span {
  flex-shrink: 0;
  font-size: 11px;
  color: #94a3b8;
}

.schema-popover pre {
  max-height: 320px;
  margin: 9px 0 0;
  padding: 10px;
  overflow: auto;
  border: 1px solid #eef2f7;
  border-radius: 8px;
  background: #0f172a;
  color: #e2e8f0;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11px;
  line-height: 1.6;
  white-space: pre;
  text-align: left;
}

.mcp-guide {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px 20px;
  border: 1px solid #e8edf4;
  border-radius: 16px;
  background: #fff;
  box-shadow: 0 1px 2px rgba(15, 23, 42, 0.03);
}

.mcp-guide__head {
  display: flex;
  align-items: flex-start;
  gap: 11px;
}

.mcp-guide__head > div {
  min-width: 0;
}

.mcp-guide__head strong {
  font-size: 13.5px;
  font-weight: 650;
  color: #0f172a;
}

.mcp-guide__head p {
  margin: 4px 0 0;
  font-size: 12px;
  line-height: 1.65;
  color: #64748b;
}

.mcp-guide code,
.dir-head code {
  padding: 1px 5px;
  border-radius: 5px;
  background: #f1f5f9;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 0.92em;
}

.mcp-guide__grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

.mcp-guide__item {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 11px 12px;
  border: 1px solid #eef2f7;
  border-radius: 10px;
  background: #f8fafc;
}

.mcp-guide__item > code {
  align-self: flex-start;
  background: #eef2ff;
  color: #3730a3;
  font-size: 11px;
  font-weight: 600;
}

.mcp-guide__item span {
  font-size: 11.5px;
  line-height: 1.6;
  color: #64748b;
}

.mcp-guide__item span code {
  background: transparent;
  padding: 0;
  color: #0f766e;
  font-size: 0.94em;
}

.mcp-guide__code {
  margin: 0;
  padding: 12px 14px;
  overflow-x: auto;
  border-radius: 10px;
  background: #0f172a;
  color: #e2e8f0;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  line-height: 1.65;
  white-space: pre;
  text-align: left;
}

.dir-stat-hint code {
  padding: 1px 4px;
  border-radius: 4px;
  background: #f1f5f9;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 0.92em;
}

.dir-state p code {
  padding: 1px 5px;
  border-radius: 5px;
  background: #f1f5f9;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 0.92em;
}

@media (max-width: 1120px) {
  .mcp-guide__grid {
    grid-template-columns: minmax(0, 1fr);
  }
}

@media (max-width: 720px) {
  .mcp-catalog-toolbar {
    align-items: stretch;
  }

  .mcp-server-filter {
    width: 100%;
  }
}
</style>
