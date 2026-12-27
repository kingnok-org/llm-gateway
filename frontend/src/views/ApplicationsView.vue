<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  CircleCheck,
  Clock,
  Delete,
  EditPen,
  Grid,
  Key,
  OfficeBuilding,
  Plus,
  Refresh,
  Search,
  User,
  WarningFilled,
} from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type { ApplicationResponse } from '@/api/types'
import ApplicationDialog from '@/components/ApplicationDialog.vue'
import GatewayKeyDialog from '@/components/GatewayKeyDialog.vue'
import { useAdminStore } from '@/stores/admin'
import {
  useApplicationStore,
  useOrganizationStore,
  useUserStore,
} from '@/stores/directory'
import { useProviderStore } from '@/stores/providers'
import { formatDateTime, formatShortDateTime } from '@/utils/format'

interface IssuedKeyNotice {
  value: string
  resourceLabel: string
  providerNames: string[]
}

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

const AVATAR_TONES = ['indigo', 'sky', 'emerald', 'amber', 'rose'] as const

const store = useApplicationStore()
const organizationStore = useOrganizationStore()
const userStore = useUserStore()
const providerStore = useProviderStore()
const admin = useAdminStore()

const query = ref('')
const statusFilter = ref<StatusFilter>('all')
const dialogVisible = ref(false)
const editingApplication = ref<ApplicationResponse | null>(null)
const togglingId = ref<string | null>(null)
const deletingId = ref<string | null>(null)
const keyDialogVisible = ref(false)
const issuedKey = ref<IssuedKeyNotice | null>(null)

function providerNames(providerIds: string[]): string[] {
  return providerIds.map(
    (providerId) =>
      providerStore.items.find((provider) => provider.id === providerId)?.name ?? '未知供应商',
  )
}

const totalCount = computed(() => store.items.length)
const enabledCount = computed(() => store.items.filter((item) => item.enabled).length)
const disabledCount = computed(() => totalCount.value - enabledCount.value)
const lastUpdated = computed(() => {
  let latest = 0
  for (const application of store.items) {
    const timestamp = Date.parse(application.updated_at)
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

const filteredApplications = computed<ApplicationResponse[]>(() => {
  const keyword = query.value.trim().toLowerCase()
  return store.items.filter((application) => {
    if (statusFilter.value === 'enabled' && !application.enabled) {
      return false
    }
    if (statusFilter.value === 'disabled' && application.enabled) {
      return false
    }
    if (!keyword) {
      return true
    }
    return [
      application.name,
      application.description,
      application.organization_name ?? '',
      application.owner_name ?? '',
      ...providerNames(application.provider_ids),
    ]
      .join(' ')
      .toLowerCase()
      .includes(keyword)
  })
})

const isFiltering = computed(() => query.value.trim().length > 0 || statusFilter.value !== 'all')
const showSkeleton = computed(() => store.loading && store.items.length === 0)

function avatarTone(id: string): string {
  let sum = 0
  for (const ch of id) {
    sum += ch.charCodeAt(0)
  }
  const tone = AVATAR_TONES[sum % AVATAR_TONES.length] ?? 'indigo'
  return `dir-avatar--${tone}`
}

function clearFilters(): void {
  query.value = ''
  statusFilter.value = 'all'
}

async function refreshAll(): Promise<void> {
  await Promise.all([
    store.fetchApplications(),
    organizationStore.fetchOrganizations(),
    userStore.fetchUsers(),
    providerStore.fetchProviders(),
  ])
}

function handleSaved(application: ApplicationResponse): void {
  if (!application.api_key) {
    return
  }
  issuedKey.value = {
    value: application.api_key,
    resourceLabel: `应用「${application.name}」`,
    providerNames: providerNames(application.provider_ids),
  }
  keyDialogVisible.value = true
}

async function handleRefresh(): Promise<void> {
  await refreshAll()
}

function openCreate(): void {
  editingApplication.value = null
  dialogVisible.value = true
}

function openEdit(application: ApplicationResponse): void {
  editingApplication.value = application
  dialogVisible.value = true
}

async function handleToggle(
  application: ApplicationResponse,
  value: string | number | boolean,
): Promise<void> {
  if (typeof value !== 'boolean' || togglingId.value !== null) {
    return
  }
  togglingId.value = application.id
  try {
    const updated = await store.updateApplication(application.id, {
      name: application.name,
      description: application.description,
      organization_id: application.organization_id,
      owner_id: application.owner_id,
      enabled: value,
      provider_ids: [...application.provider_ids],
    })
    ElMessage.success(updated.enabled ? `已启用「${updated.name}」` : `已停用「${updated.name}」`)
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    togglingId.value = null
  }
}

async function handleDelete(application: ApplicationResponse): Promise<void> {
  if (deletingId.value !== null) {
    return
  }
  try {
    await ElMessageBox.confirm(
      `删除「${application.name}」后，该应用的登记信息将无法恢复。`,
      '删除应用',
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

  deletingId.value = application.id
  try {
    await store.deleteApplication(application.id)
    ElMessage.success(`已删除「${application.name}」`)
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    deletingId.value = null
  }
}

onMounted(() => {
  void refreshAll()
})

watch(
  () => admin.token,
  () => {
    void refreshAll()
  },
)
</script>

<template>
  <div class="dir-page">
    <section class="dir-head">
      <div class="dir-head__text">
        <div class="dir-eyebrow">
          <span class="dir-eyebrow__dot" />
          APPLICATION DIRECTORY
        </div>
        <h1>应用管理</h1>
        <p>维护应用登记信息，可将应用关联到组织并指定负责人；组织或人员被删除时会自动解除对应绑定。</p>
      </div>
      <div class="dir-head__actions">
        <el-button :icon="Refresh" :loading="store.loading" @click="handleRefresh">刷新</el-button>
        <el-button type="primary" :icon="Plus" @click="openCreate">添加应用</el-button>
      </div>
    </section>

    <section class="dir-stats" aria-label="应用概览">
      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--indigo">
          <el-icon :size="20"><Grid /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">应用总数</span>
          <strong class="dir-stat-value">{{ totalCount }}</strong>
          <span class="dir-stat-hint">已登记的应用数量</span>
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
            {{ disabledCount > 0 ? `${disabledCount} 个已停用` : '全部应用均处于启用状态' }}
          </span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--rose">
          <el-icon :size="20"><Grid /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">已停用</span>
          <strong class="dir-stat-value">{{ disabledCount }}</strong>
          <span class="dir-stat-hint">仅保留记录，暂不对外使用</span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--amber">
          <el-icon :size="20"><Clock /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">最近更新</span>
          <strong class="dir-stat-value dir-stat-value--time">{{ lastUpdatedText }}</strong>
          <span class="dir-stat-hint">应用信息变更实时生效</span>
        </div>
      </article>
    </section>

    <section class="dir-panel">
      <div class="dir-toolbar">
        <div class="dir-toolbar-left">
          <el-input
            v-model="query"
            class="dir-search"
            placeholder="搜索应用名称、组织、负责人或描述"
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
          显示 {{ filteredApplications.length }} / {{ totalCount }} 个应用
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

      <div
        v-if="showSkeleton"
        class="dir-skeleton"
        aria-label="正在加载应用列表"
        aria-busy="true"
      >
        <div v-for="index in 4" :key="index" class="dir-skeleton-row">
          <span class="dir-skeleton-block dir-skeleton-avatar" />
          <div class="dir-skeleton-lines">
            <span class="dir-skeleton-block dir-skeleton-line dir-skeleton-line--title" />
            <span class="dir-skeleton-block dir-skeleton-line dir-skeleton-line--sub" />
          </div>
          <span class="dir-skeleton-block dir-skeleton-pill" />
          <span class="dir-skeleton-block dir-skeleton-pill dir-skeleton-pill--tiny" />
        </div>
      </div>

      <div v-else-if="store.error && store.items.length === 0" class="dir-state">
        <span class="dir-state-icon dir-state-icon--error">
          <el-icon :size="28"><WarningFilled /></el-icon>
        </span>
        <h2>无法加载应用列表</h2>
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
          <el-icon :size="28"><Grid /></el-icon>
        </span>
        <h2>还没有登记任何应用</h2>
        <p>添加第一个应用后，可以为它指定所属组织与负责人。</p>
        <div class="dir-state-actions">
          <el-button type="primary" :icon="Plus" @click="openCreate">添加第一个应用</el-button>
        </div>
      </div>

      <div v-else-if="filteredApplications.length === 0" class="dir-state dir-state--compact">
        <span class="dir-state-icon dir-state-icon--muted">
          <el-icon :size="26"><Search /></el-icon>
        </span>
        <h2>没有匹配的应用</h2>
        <p>没有找到符合当前搜索词或状态筛选条件的应用。</p>
        <div class="dir-state-actions">
          <el-button :disabled="!isFiltering" @click="clearFilters">清除筛选条件</el-button>
        </div>
      </div>

      <el-table
        v-else
        v-loading="store.loading"
        :data="filteredApplications"
        row-key="id"
        class="dir-table"
        table-layout="fixed"
      >
        <el-table-column label="应用" min-width="220">
          <template #default="{ row }">
            <div class="dir-entity-cell">
              <span class="dir-avatar" :class="avatarTone(row.id)">
                <el-icon :size="18"><Grid /></el-icon>
              </span>
              <div class="dir-entity-text">
                <div class="dir-name-line">
                  <strong>{{ row.name }}</strong>
                </div>
                <span class="dir-subtext" :title="row.description">
                  {{ row.description || '暂无描述' }}
                </span>
              </div>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="所属组织" min-width="150">
          <template #default="{ row }">
            <span v-if="row.organization_name" class="dir-org-cell">
              <el-icon :size="14"><OfficeBuilding /></el-icon>
              <span class="dir-role-tag">{{ row.organization_name }}</span>
            </span>
            <span v-else class="dir-muted-pill">未分配</span>
          </template>
        </el-table-column>

        <el-table-column label="负责人" min-width="130">
          <template #default="{ row }">
            <span v-if="row.owner_name" class="dir-org-cell">
              <el-icon :size="14"><User /></el-icon>
              <span class="dir-role-tag">{{ row.owner_name }}</span>
            </span>
            <span v-else class="dir-muted-pill">未分配</span>
          </template>
        </el-table-column>

        <el-table-column label="关联供应商 / API Key" min-width="190">
          <template #default="{ row }">
            <div class="dir-provider-cell">
              <div class="dir-provider-tags">
                <span
                  v-for="name in providerNames(row.provider_ids).slice(0, 2)"
                  :key="name"
                  class="dir-role-tag"
                >
                  {{ name }}
                </span>
                <span v-if="row.provider_ids.length > 2" class="dir-muted-pill">
                  +{{ row.provider_ids.length - 2 }}
                </span>
              </div>
              <span class="dir-subtext">{{ row.api_key_masked || '—' }}</span>
            </div>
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
            <span class="dir-updated">{{ formatDateTime(row.updated_at) }}</span>
          </template>
        </el-table-column>

        <el-table-column label="操作" width="140" align="right">
          <template #default="{ row }">
            <div class="dir-actions">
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

    <section class="dir-footnote">
      <div class="dir-footnote-item">
        <el-icon :size="16"><Grid /></el-icon>
        <span>应用名称不区分大小写唯一。</span>
      </div>
      <div class="dir-footnote-item">
        <el-icon :size="16"><OfficeBuilding /></el-icon>
        <span>组织或负责人被删除后，应用会自动变为未分配状态。</span>
      </div>
      <div class="dir-footnote-item">
        <el-icon :size="16"><Key /></el-icon>
        <span>创建应用会生成独立 API Key（仅展示一次），仅可访问关联供应商下的模型。</span>
      </div>
    </section>

    <ApplicationDialog
      v-model="dialogVisible"
      :application="editingApplication"
      :organizations="organizationStore.items"
      :users="userStore.items"
      :providers="providerStore.items"
      @saved="handleSaved"
    />

    <GatewayKeyDialog
      v-model="keyDialogVisible"
      :api-key="issuedKey?.value ?? ''"
      :resource-label="issuedKey?.resourceLabel ?? ''"
      :provider-names="issuedKey?.providerNames ?? []"
      @closed="issuedKey = null"
    />
  </div>
</template>
