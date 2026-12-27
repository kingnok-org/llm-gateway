<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ElMessage, ElMessageBox, ElNotification } from 'element-plus'
import {
  CircleCheck,
  CircleClose,
  Clock,
  Connection,
  Cpu,
  Delete,
  EditPen,
  Key,
  Plus,
  Refresh,
  Search,
  TrendCharts,
  WarningFilled,
} from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type { ProviderKind, ProviderResponse } from '@/api/types'
import ProviderDialog from '@/components/ProviderDialog.vue'
import { KIND_META } from '@/constants/providers'
import type { KindMeta } from '@/constants/providers'
import { useAdminStore } from '@/stores/admin'
import { useProviderStore } from '@/stores/providers'
import { formatDateTime, formatShortDateTime } from '@/utils/format'

type StatusFilter = 'all' | 'enabled' | 'disabled'

interface FilterOption {
  value: StatusFilter
  label: string
}

const FILTER_OPTIONS: readonly FilterOption[] = [
  { value: 'all', label: '全部' },
  { value: 'enabled', label: '已启用' },
  { value: 'disabled', label: '已停用' },
]

const store = useProviderStore()
const admin = useAdminStore()

const query = ref('')
const statusFilter = ref<StatusFilter>('all')
const modelFilters = ref<Record<string, string>>({})
const dialogVisible = ref(false)
const editingProvider = ref<ProviderResponse | null>(null)
const testingId = ref<string | null>(null)
const togglingId = ref<string | null>(null)
const deletingId = ref<string | null>(null)

function kindMeta(kind: ProviderKind): KindMeta {
  return KIND_META[kind]
}

const totalCount = computed(() => store.items.length)
const enabledCount = computed(() => store.items.filter((item) => item.enabled).length)
const disabledCount = computed(() => totalCount.value - enabledCount.value)
const uniqueModelCount = computed(() => {
  const models = new Set<string>()
  for (const provider of store.items) {
    for (const model of provider.models) {
      models.add(model)
    }
  }
  return models.size
})
const lastUpdated = computed(() => {
  let latest = 0
  for (const provider of store.items) {
    const timestamp = Date.parse(provider.updated_at)
    if (!Number.isNaN(timestamp) && timestamp > latest) {
      latest = timestamp
    }
  }
  return latest > 0 ? new Date(latest).toISOString() : ''
})
const lastUpdatedText = computed(() =>
  lastUpdated.value ? formatShortDateTime(lastUpdated.value) : '暂无',
)

const filterCounts = computed<Record<StatusFilter, number>>(() => ({
  all: totalCount.value,
  enabled: enabledCount.value,
  disabled: disabledCount.value,
}))

const filteredProviders = computed<ProviderResponse[]>(() => {
  const keyword = query.value.trim().toLowerCase()
  return store.items.filter((provider) => {
    if (statusFilter.value === 'enabled' && !provider.enabled) {
      return false
    }
    if (statusFilter.value === 'disabled' && provider.enabled) {
      return false
    }
    if (!keyword) {
      return true
    }
    const haystack = [
      provider.name,
      provider.base_url,
      provider.kind,
      kindMeta(provider.kind).label,
      ...provider.models,
    ]
      .join(' ')
      .toLowerCase()
    return haystack.includes(keyword)
  })
})

const isFiltering = computed(() => query.value.trim().length > 0 || statusFilter.value !== 'all')
const showSkeleton = computed(() => store.loading && store.items.length === 0)

function clearFilters(): void {
  query.value = ''
  statusFilter.value = 'all'
}

function modelFilter(providerId: string): string {
  return modelFilters.value[providerId] ?? ''
}

function setModelFilter(providerId: string, value: string): void {
  modelFilters.value = { ...modelFilters.value, [providerId]: value }
}

function resetModelFilter(providerId: string): void {
  if (!modelFilters.value[providerId]) {
    return
  }
  const next = { ...modelFilters.value }
  delete next[providerId]
  modelFilters.value = next
}

function filteredModels(provider: ProviderResponse): string[] {
  const keyword = modelFilter(provider.id).trim().toLowerCase()
  if (!keyword) {
    return provider.models
  }
  return provider.models.filter((model) => model.toLowerCase().includes(keyword))
}

function modelCountLabel(provider: ProviderResponse): string {
  const total = provider.models.length
  if (!modelFilter(provider.id).trim()) {
    return `共 ${total} 个`
  }
  return `匹配 ${filteredModels(provider).length} / ${total}`
}

async function handleRefresh(): Promise<void> {
  await store.fetchProviders()
}

function openCreate(): void {
  editingProvider.value = null
  dialogVisible.value = true
}

function openEdit(provider: ProviderResponse): void {
  editingProvider.value = provider
  dialogVisible.value = true
}

async function handleToggle(provider: ProviderResponse, value: string | number | boolean): Promise<void> {
  if (typeof value !== 'boolean' || togglingId.value !== null) {
    return
  }
  togglingId.value = provider.id
  try {
    const updated = await store.updateProvider(provider.id, {
      name: provider.name,
      kind: provider.kind,
      base_url: provider.base_url,
      models: provider.models,
      enabled: value,
      timeout_secs: provider.timeout_secs,
    })
    ElMessage.success(updated.enabled ? `已启用「${updated.name}」` : `已停用「${updated.name}」`)
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    togglingId.value = null
  }
}

async function handleTest(provider: ProviderResponse): Promise<void> {
  if (testingId.value !== null) {
    return
  }
  testingId.value = provider.id
  try {
    const result = await store.testProvider(provider.id)
    const detail = `${result.message} · 耗时 ${result.latency_ms} ms`
    if (result.ok) {
      ElNotification({
        title: `连接成功 · ${provider.name}`,
        message: detail,
        type: 'success',
        duration: 4500,
        position: 'top-right',
      })
    } else {
      ElNotification({
        title: `连接失败 · ${provider.name}`,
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

async function handleDelete(provider: ProviderResponse): Promise<void> {
  if (deletingId.value !== null) {
    return
  }
  try {
    await ElMessageBox.confirm(
      `删除「${provider.name}」后，路由到该供应商的模型将立即不可用，且操作无法恢复。`,
      '删除供应商',
      {
        confirmButtonText: '确认删除',
        cancelButtonText: '取消',
        type: 'warning',
        confirmButtonClass: 'el-button--danger',
      },
    )
  } catch (error: unknown) {
    if (error === 'cancel' || error === 'close') {
      return
    }
    return
  }

  deletingId.value = provider.id
  try {
    await store.deleteProvider(provider.id)
    ElMessage.success(`已删除「${provider.name}」`)
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    deletingId.value = null
  }
}

onMounted(() => {
  void store.fetchProviders()
})

watch(
  () => admin.token,
  () => {
    void store.fetchProviders()
  },
)
</script>

<template>
  <div class="providers-page">
    <section class="page-head">
      <div class="page-head__text">
        <div class="eyebrow">
          <span class="eyebrow__dot" />
          PROVIDER ROUTING
        </div>
        <h1>供应商管理</h1>
        <p>
          统一接入 OpenAI、Anthropic、Gemini、Ollama 与任意 OpenAI
          兼容上游；客户端只需使用模型名，即可由网关完成协议转换与路由。
        </p>
      </div>
      <div class="page-head__actions">
        <el-button :icon="Refresh" :loading="store.loading" @click="handleRefresh">刷新</el-button>
        <el-button type="primary" :icon="Plus" @click="openCreate">添加供应商</el-button>
      </div>
    </section>

    <section class="stats-grid" aria-label="供应商概览">
      <article class="stat-card">
        <span class="stat-card__icon stat-card__icon--indigo">
          <el-icon :size="20"><Connection /></el-icon>
        </span>
        <div class="stat-card__body">
          <span class="stat-card__label">供应商总数</span>
          <strong class="stat-card__value">{{ totalCount }}</strong>
          <span class="stat-card__hint">已配置的上游服务</span>
        </div>
      </article>

      <article class="stat-card">
        <span class="stat-card__icon stat-card__icon--emerald">
          <el-icon :size="20"><CircleCheck /></el-icon>
        </span>
        <div class="stat-card__body">
          <span class="stat-card__label">已启用</span>
          <strong class="stat-card__value">{{ enabledCount }}</strong>
          <span class="stat-card__hint">
            {{ disabledCount > 0 ? `${disabledCount} 个已停用` : '全部供应商均参与路由' }}
          </span>
        </div>
      </article>

      <article class="stat-card">
        <span class="stat-card__icon stat-card__icon--sky">
          <el-icon :size="20"><Cpu /></el-icon>
        </span>
        <div class="stat-card__body">
          <span class="stat-card__label">模型名称</span>
          <strong class="stat-card__value">{{ uniqueModelCount }}</strong>
          <span class="stat-card__hint">去重后的可用模型数</span>
        </div>
      </article>

      <article class="stat-card">
        <span class="stat-card__icon stat-card__icon--amber">
          <el-icon :size="20"><Clock /></el-icon>
        </span>
        <div class="stat-card__body">
          <span class="stat-card__label">最近更新</span>
          <strong class="stat-card__value stat-card__value--time">{{ lastUpdatedText }}</strong>
          <span class="stat-card__hint">配置变更实时生效，无需重启</span>
        </div>
      </article>
    </section>

    <section class="panel">
      <div class="panel-toolbar">
        <div class="toolbar-left">
          <el-input
            v-model="query"
            class="search-input"
            placeholder="搜索名称、模型、类型或 Base URL"
            clearable
            :prefix-icon="Search"
          />
          <div class="filter-pills" role="group" aria-label="按状态筛选">
            <button
              v-for="option in FILTER_OPTIONS"
              :key="option.value"
              type="button"
              class="filter-pill"
              :class="{ 'is-active': statusFilter === option.value }"
              :aria-pressed="statusFilter === option.value"
              @click="statusFilter = option.value"
            >
              {{ option.label }}
              <span>{{ filterCounts[option.value] }}</span>
            </button>
          </div>
        </div>
        <span class="result-count">
          显示 {{ filteredProviders.length }} / {{ totalCount }} 个供应商
        </span>
      </div>

      <div v-if="store.error && store.items.length > 0" class="inline-error" role="alert">
        <el-icon :size="17"><WarningFilled /></el-icon>
        <span>{{ store.error }}</span>
        <div class="inline-error__actions">
          <el-button size="small" @click="handleRefresh">重试</el-button>
          <el-button size="small" text type="primary" @click="admin.openTokenDialog()">
            设置令牌
          </el-button>
        </div>
      </div>

      <div v-if="showSkeleton" class="skeleton-table" aria-label="正在加载供应商列表" aria-busy="true">
        <div v-for="index in 4" :key="index" class="skeleton-row">
          <span class="skeleton-block skeleton-avatar" />
          <div class="skeleton-lines">
            <span class="skeleton-block skeleton-line skeleton-line--title" />
            <span class="skeleton-block skeleton-line skeleton-line--sub" />
          </div>
          <span class="skeleton-block skeleton-pill" />
          <span class="skeleton-block skeleton-pill skeleton-pill--short" />
          <span class="skeleton-block skeleton-pill skeleton-pill--tiny" />
        </div>
      </div>

      <div v-else-if="store.error && store.items.length === 0" class="state-block">
        <span class="state-icon state-icon--error">
          <el-icon :size="28"><WarningFilled /></el-icon>
        </span>
        <h2>无法加载供应商列表</h2>
        <p>{{ store.error }}</p>
        <div class="state-actions">
          <el-button type="primary" :icon="Refresh" :loading="store.loading" @click="handleRefresh">
            重新加载
          </el-button>
          <el-button :icon="Key" @click="admin.openTokenDialog()">设置管理员令牌</el-button>
        </div>
        <p class="state-tip">
          请确认网关服务已在 <code>http://127.0.0.1:8080</code> 启动，并已配置正确的
          <code>GATEWAY_ADMIN_TOKEN</code>。
        </p>
      </div>

      <div v-else-if="store.items.length === 0" class="state-block">
        <span class="state-icon state-icon--brand">
          <el-icon :size="28"><Connection /></el-icon>
        </span>
        <h2>还没有配置任何供应商</h2>
        <p>
          添加第一个 LLM 供应商后，网关会立即开放对应的 <code>/v1/chat/completions</code> 路由。
        </p>
        <div class="state-actions">
          <el-button type="primary" :icon="Plus" @click="openCreate">添加第一个供应商</el-button>
        </div>
        <div class="protocol-hints" aria-label="支持的供应商类型">
          <span><i class="dot dot--teal" />OpenAI</span>
          <span><i class="dot dot--orange" />Anthropic</span>
          <span><i class="dot dot--blue" />Google Gemini</span>
          <span><i class="dot dot--slate" />Ollama</span>
          <span><i class="dot dot--indigo" />OpenAI 兼容</span>
        </div>
      </div>

      <div v-else-if="filteredProviders.length === 0" class="state-block state-block--compact">
        <span class="state-icon state-icon--muted">
          <el-icon :size="26"><Search /></el-icon>
        </span>
        <h2>没有匹配的供应商</h2>
        <p>没有找到符合当前搜索词或状态筛选条件的供应商。</p>
        <div class="state-actions">
          <el-button :disabled="!isFiltering" @click="clearFilters">清除筛选条件</el-button>
        </div>
      </div>

      <el-table
        v-else
        v-loading="store.loading"
        :data="filteredProviders"
        row-key="id"
        class="provider-table"
        table-layout="fixed"
      >
        <el-table-column label="供应商" min-width="220">
          <template #default="{ row }">
            <div class="provider-cell">
              <span
                class="kind-mark"
                :style="{ color: kindMeta(row.kind).color, background: kindMeta(row.kind).soft }"
              >
                {{ kindMeta(row.kind).monogram }}
              </span>
              <div class="provider-cell__text">
                <div class="provider-name-line">
                  <strong>{{ row.name }}</strong>
                  <span
                    class="kind-tag"
                    :style="{ color: kindMeta(row.kind).color, background: kindMeta(row.kind).soft }"
                  >
                    {{ kindMeta(row.kind).label }}
                  </span>
                </div>
                <span class="provider-url" :title="row.base_url">{{ row.base_url }}</span>
              </div>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="模型" min-width="160">
          <template #default="{ row }">
            <el-popover
              v-if="row.models.length > 2"
              placement="bottom-start"
              trigger="hover"
              :width="380"
              :show-after="120"
              popper-class="provider-models-popover"
              @hide="resetModelFilter(row.id)"
            >
              <template #reference>
                <div class="model-tags">
                  <span
                    v-for="model in row.models.slice(0, 2)"
                    :key="model"
                    class="model-tag"
                    :title="model"
                  >
                    {{ model }}
                  </span>
                  <span class="model-tag model-tag--more">
                    +{{ row.models.length - 2 }}
                  </span>
                </div>
              </template>
              <div class="models-popover">
                <div class="models-popover__head">
                  <div class="models-popover__title">
                    <strong>{{ row.name }} 模型列表</strong>
                    <span>{{ modelCountLabel(row) }}</span>
                  </div>
                  <el-input
                    class="models-popover__filter"
                    :model-value="modelFilter(row.id)"
                    size="small"
                    clearable
                    :prefix-icon="Search"
                    placeholder="关键字过滤"
                    @update:model-value="(value) => setModelFilter(row.id, value)"
                  />
                </div>
                <ul v-if="filteredModels(row).length > 0" class="models-popover__list">
                  <li v-for="model in filteredModels(row)" :key="model">{{ model }}</li>
                </ul>
                <div v-else class="models-popover__empty">未找到匹配的模型</div>
              </div>
            </el-popover>
            <div v-else class="model-tags">
              <span
                v-for="model in row.models"
                :key="model"
                class="model-tag"
                :title="model"
              >
                {{ model }}
              </span>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="API Key" min-width="118">
          <template #default="{ row }">
            <span v-if="row.api_key_masked" class="masked-key" title="已加密存储，仅显示脱敏提示">
              {{ row.api_key_masked }}
            </span>
            <span v-else class="muted-pill">未设置</span>
          </template>
        </el-table-column>

        <el-table-column label="超时" width="64" align="center">
          <template #default="{ row }">
            <span class="timeout-value">{{ row.timeout_secs }}s</span>
          </template>
        </el-table-column>

        <el-table-column label="状态" width="76" align="center">
          <template #default="{ row }">
            <el-switch
              :model-value="row.enabled"
              :loading="togglingId === row.id"
              :disabled="togglingId !== null && togglingId !== row.id"
              :aria-label="`${row.enabled ? '停用' : '启用'} ${row.name}`"
              @change="(value) => handleToggle(row, value)"
            />
          </template>
        </el-table-column>

        <el-table-column label="更新时间" width="138">
          <template #default="{ row }">
            <span class="updated-text">{{ formatDateTime(row.updated_at) }}</span>
          </template>
        </el-table-column>

        <el-table-column label="操作" width="188" align="right">
          <template #default="{ row }">
            <div class="row-actions">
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
    </section>

    <section class="page-footnote">
      <div class="footnote-item">
        <el-icon :size="16"><TrendCharts /></el-icon>
        <span>流式请求以 SSE 零缓冲透传，OpenAI 兼容上游原样转发。</span>
      </div>
      <div class="footnote-item">
        <el-icon :size="16"><CircleClose /></el-icon>
        <span>上游错误统一转换为 OpenAI 错误格式，不暴露原始响应体。</span>
      </div>
      <div class="footnote-item">
        <el-icon :size="16"><Key /></el-icon>
        <span>API Key 使用 AES-256-GCM 加密存储，仅展示末四位提示。</span>
      </div>
    </section>

    <ProviderDialog v-model="dialogVisible" :provider="editingProvider" />
  </div>
</template>

<style scoped>
.providers-page {
  display: flex;
  flex-direction: column;
  gap: 22px;
}

.page-head {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 24px;
}

.page-head__text {
  min-width: 0;
}

.eyebrow {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  margin-bottom: 10px;
  font-size: 10.5px;
  font-weight: 700;
  letter-spacing: 0.16em;
  color: #6366f1;
}

.eyebrow__dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #6366f1;
  box-shadow: 0 0 0 3px rgba(99, 102, 241, 0.14);
}

.page-head h1 {
  margin: 0;
  font-size: 26px;
  font-weight: 700;
  line-height: 1.25;
  letter-spacing: -0.02em;
  color: #0f172a;
}

.page-head p {
  max-width: 720px;
  margin: 9px 0 0;
  font-size: 13.5px;
  line-height: 1.7;
  color: #64748b;
}

.page-head__actions {
  display: flex;
  gap: 9px;
  flex-shrink: 0;
  padding-bottom: 2px;
}

.stats-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 14px;
}

.stat-card {
  display: flex;
  align-items: flex-start;
  gap: 13px;
  padding: 17px 18px;
  border: 1px solid #e8edf4;
  border-radius: 14px;
  background: #fff;
  box-shadow: 0 1px 2px rgba(15, 23, 42, 0.03);
}

.stat-card__icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  border-radius: 11px;
  flex-shrink: 0;
}

.stat-card__icon--indigo {
  color: #4f46e5;
  background: #eef2ff;
}

.stat-card__icon--emerald {
  color: #059669;
  background: #ecfdf5;
}

.stat-card__icon--sky {
  color: #0284c7;
  background: #f0f9ff;
}

.stat-card__icon--amber {
  color: #d97706;
  background: #fffbeb;
}

.stat-card__body {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.stat-card__label {
  font-size: 12px;
  font-weight: 500;
  color: #64748b;
}

.stat-card__value {
  margin-top: 2px;
  font-size: 26px;
  font-weight: 700;
  line-height: 1.15;
  letter-spacing: -0.02em;
  color: #0f172a;
  font-variant-numeric: tabular-nums;
}

.stat-card__value--time {
  font-size: 20px;
  line-height: 30px;
  white-space: nowrap;
}

.stat-card__hint {
  margin-top: 5px;
  font-size: 11.5px;
  line-height: 1.45;
  color: #94a3b8;
}

.panel {
  border: 1px solid #e8edf4;
  border-radius: 16px;
  background: #fff;
  box-shadow: 0 1px 2px rgba(15, 23, 42, 0.03), 0 12px 30px -24px rgba(15, 23, 42, 0.18);
  overflow: hidden;
}

.panel-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 15px 18px;
  border-bottom: 1px solid #eef2f7;
}

.toolbar-left {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  min-width: 0;
}

.search-input {
  width: 290px;
}

.search-input :deep(.el-input__wrapper) {
  border-radius: 9px;
  box-shadow: 0 0 0 1px #e2e8f0 inset;
}

.filter-pills {
  display: inline-flex;
  padding: 3px;
  border-radius: 10px;
  background: #f1f5f9;
}

.filter-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 5px 11px;
  border: none;
  border-radius: 7px;
  background: transparent;
  font-size: 12px;
  font-weight: 500;
  color: #64748b;
  white-space: nowrap;
  cursor: pointer;
  transition:
    background 0.16s ease,
    color 0.16s ease,
    box-shadow 0.16s ease;
}

.filter-pill span {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 17px;
  height: 17px;
  padding: 0 4px;
  border-radius: 5px;
  background: rgba(100, 116, 139, 0.12);
  font-size: 10px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.filter-pill:hover {
  color: #334155;
}

.filter-pill.is-active {
  color: #3730a3;
  background: #fff;
  box-shadow: 0 1px 3px rgba(15, 23, 42, 0.1);
}

.filter-pill.is-active span {
  color: #4338ca;
  background: #eef2ff;
}

.result-count {
  font-size: 12px;
  color: #94a3b8;
  white-space: nowrap;
}

.inline-error {
  display: flex;
  align-items: center;
  gap: 9px;
  margin: 14px 18px 0;
  padding: 10px 13px;
  border: 1px solid #fecaca;
  border-radius: 10px;
  background: #fef2f2;
  font-size: 12.5px;
  color: #b91c1c;
}

.inline-error__actions {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.state-block {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 58px 24px 54px;
  text-align: center;
}

.state-block--compact {
  padding: 44px 24px;
}

.state-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 62px;
  height: 62px;
  margin-bottom: 16px;
  border-radius: 18px;
}

.state-icon--brand {
  color: #4f46e5;
  background: linear-gradient(135deg, #eef2ff, #e0e7ff);
  box-shadow: 0 10px 24px -12px rgba(79, 70, 229, 0.45);
}

.state-icon--error {
  color: #dc2626;
  background: #fef2f2;
}

.state-icon--muted {
  color: #64748b;
  background: #f1f5f9;
}

.state-block h2 {
  margin: 0;
  font-size: 17px;
  font-weight: 650;
  color: #0f172a;
}

.state-block p {
  max-width: 520px;
  margin: 9px 0 0;
  font-size: 13px;
  line-height: 1.7;
  color: #64748b;
}

.state-block code {
  padding: 1px 5px;
  border-radius: 5px;
  background: #f1f5f9;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 0.92em;
}

.state-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 9px;
  margin-top: 20px;
}

.state-tip {
  margin-top: 18px !important;
  font-size: 12px !important;
  color: #94a3b8 !important;
}

.protocol-hints {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 8px 16px;
  margin-top: 28px;
  padding-top: 20px;
  border-top: 1px dashed #e2e8f0;
  font-size: 11.5px;
  color: #64748b;
}

.protocol-hints span {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
}

.dot--teal {
  background: #0f766e;
}

.dot--orange {
  background: #b45309;
}

.dot--blue {
  background: #1d4ed8;
}

.dot--slate {
  background: #334155;
}

.dot--indigo {
  background: #4f46e5;
}

.skeleton-table {
  padding: 6px 18px 14px;
}

.skeleton-row {
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 17px 0;
  border-bottom: 1px solid #f1f5f9;
}

.skeleton-row:last-child {
  border-bottom: none;
}

.skeleton-block {
  display: block;
  border-radius: 7px;
  background: linear-gradient(90deg, #f1f5f9 25%, #e8edf4 37%, #f1f5f9 63%);
  background-size: 400% 100%;
  animation: shimmer 1.4s ease infinite;
}

.skeleton-avatar {
  width: 40px;
  height: 40px;
  border-radius: 11px;
  flex-shrink: 0;
}

.skeleton-lines {
  display: flex;
  flex-direction: column;
  gap: 8px;
  flex: 1;
  min-width: 0;
}

.skeleton-line {
  height: 10px;
}

.skeleton-line--title {
  width: 42%;
}

.skeleton-line--sub {
  width: 28%;
  height: 8px;
}

.skeleton-pill {
  width: 110px;
  height: 24px;
  border-radius: 7px;
}

.skeleton-pill--short {
  width: 72px;
}

.skeleton-pill--tiny {
  width: 44px;
}

.provider-table {
  --el-table-border-color: #eef2f7;
  --el-table-header-bg-color: #f8fafc;
  --el-table-header-text-color: #64748b;
  --el-table-row-hover-bg-color: #fafbff;
  --el-table-text-color: #334155;
  font-size: 12.5px;
}

.provider-table :deep(th.el-table__cell) {
  padding: 11px 0;
  font-size: 11.5px;
  font-weight: 600;
  letter-spacing: 0.02em;
}

.provider-table :deep(td.el-table__cell) {
  padding: 13px 0;
}

.provider-table :deep(.cell) {
  padding: 0 12px;
}

.provider-table :deep(.el-table__inner-wrapper::before) {
  display: none;
}

.provider-cell {
  display: flex;
  align-items: center;
  gap: 11px;
  min-width: 0;
}

.kind-mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 38px;
  height: 38px;
  border-radius: 11px;
  font-size: 11px;
  font-weight: 750;
  letter-spacing: -0.02em;
  flex-shrink: 0;
}

.provider-cell__text {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.provider-name-line {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}

.provider-name-line strong {
  font-size: 13.5px;
  font-weight: 600;
  color: #0f172a;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.kind-tag {
  padding: 2px 6px;
  border-radius: 5px;
  font-size: 10px;
  font-weight: 600;
  line-height: 1.4;
  white-space: nowrap;
  flex-shrink: 0;
}

.provider-url {
  font-size: 11.5px;
  color: #94a3b8;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.model-tags {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
}

.model-tag {
  display: inline-block;
  max-width: 100px;
  padding: 3px 7px;
  border: 1px solid #e2e8f0;
  border-radius: 6px;
  background: #f8fafc;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 10.5px;
  line-height: 1.4;
  color: #475569;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.model-tag--more {
  border-color: #e0e7ff;
  background: #eef2ff;
  color: #4338ca;
  font-family: inherit;
  font-weight: 600;
  cursor: pointer;
}

.model-tag--more:hover {
  border-color: #c7d2fe;
  background: #e0e7ff;
}

:global(.provider-models-popover.el-popper) {
  padding: 0;
  border-color: #e2e8f0;
  border-radius: 12px;
  box-shadow: 0 18px 42px -18px rgba(15, 23, 42, 0.35);
}

.models-popover {
  padding: 12px 13px 13px;
}

.models-popover__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding-bottom: 9px;
  border-bottom: 1px solid #eef2f7;
}

.models-popover__title {
  display: flex;
  align-items: baseline;
  gap: 8px;
  min-width: 0;
}

.models-popover__title strong {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12.5px;
  font-weight: 650;
  color: #0f172a;
}

.models-popover__title span {
  flex-shrink: 0;
  font-size: 11px;
  color: #94a3b8;
  white-space: nowrap;
}

.models-popover__filter {
  flex-shrink: 0;
  width: 148px;
}

.models-popover__filter :deep(.el-input__wrapper) {
  border-radius: 7px;
}

.models-popover__empty {
  padding: 24px 8px 18px;
  font-size: 12px;
  color: #94a3b8;
  text-align: center;
}

.models-popover__list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-height: 260px;
  margin: 9px 0 0;
  padding: 0 2px 0 0;
  overflow-y: auto;
  list-style: none;
}

.models-popover__list li {
  padding: 5px 8px;
  border: 1px solid #eef2f7;
  border-radius: 7px;
  background: #f8fafc;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  line-height: 1.45;
  color: #334155;
  text-align: left;
  word-break: break-all;
}

.masked-key {
  display: inline-block;
  padding: 3px 7px;
  border-radius: 6px;
  background: #f8fafc;
  border: 1px solid #e2e8f0;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11px;
  letter-spacing: 0.02em;
  color: #475569;
  white-space: nowrap;
}

.muted-pill {
  display: inline-block;
  padding: 3px 8px;
  border-radius: 6px;
  background: #f1f5f9;
  font-size: 11px;
  color: #94a3b8;
  white-space: nowrap;
}

.timeout-value {
  display: inline-block;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  color: #475569;
}

.updated-text {
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
  color: #64748b;
  white-space: nowrap;
}

.row-actions {
  display: inline-flex;
  align-items: center;
  justify-content: flex-end;
  gap: 1px;
  white-space: nowrap;
}

.row-actions :deep(.el-button + .el-button) {
  margin-left: 4px;
}

.row-actions :deep(.el-button) {
  padding: 4px 3px;
  font-size: 12px;
}

.page-footnote {
  display: flex;
  flex-wrap: wrap;
  gap: 10px 24px;
  padding: 2px 4px;
}

.footnote-item {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: 11.5px;
  line-height: 1.5;
  color: #94a3b8;
}

.footnote-item .el-icon {
  color: #a5b4fc;
  flex-shrink: 0;
}

@keyframes shimmer {
  0% {
    background-position: 100% 0;
  }
  100% {
    background-position: 0 0;
  }
}

@media (max-width: 1120px) {
  .stats-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 720px) {
  .page-head {
    flex-direction: column;
    align-items: stretch;
    gap: 16px;
  }

  .page-head__actions {
    justify-content: flex-end;
  }

  .panel-toolbar {
    flex-direction: column;
    align-items: stretch;
  }

  .toolbar-left {
    align-items: stretch;
  }

  .search-input {
    width: 100%;
  }

  .result-count {
    align-self: flex-end;
  }

  .inline-error {
    flex-wrap: wrap;
  }

  .inline-error__actions {
    margin-left: 0;
    width: 100%;
  }
}

@media (max-width: 520px) {
  .stats-grid {
    grid-template-columns: minmax(0, 1fr);
  }

  .page-head h1 {
    font-size: 22px;
  }
}
</style>
