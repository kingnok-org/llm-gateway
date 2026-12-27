<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  CircleCheck,
  Clock,
  Delete,
  EditPen,
  Key,
  OfficeBuilding,
  Plus,
  Refresh,
  Search,
  User,
  UserFilled,
  WarningFilled,
} from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type { UserResponse } from '@/api/types'
import GatewayKeyDialog from '@/components/GatewayKeyDialog.vue'
import UserDialog from '@/components/UserDialog.vue'
import { useAdminStore } from '@/stores/admin'
import { useOrganizationStore, useUserStore } from '@/stores/directory'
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

const AVATAR_TONES = ['sky', 'indigo', 'emerald', 'amber', 'rose'] as const

const store = useUserStore()
const organizationStore = useOrganizationStore()
const providerStore = useProviderStore()
const admin = useAdminStore()

const query = ref('')
const statusFilter = ref<StatusFilter>('all')
const dialogVisible = ref(false)
const editingUser = ref<UserResponse | null>(null)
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
const unassignedCount = computed(
  () => store.items.filter((item) => !item.organization_id).length,
)
const lastUpdated = computed(() => {
  let latest = 0
  for (const user of store.items) {
    const timestamp = Date.parse(user.updated_at)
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

const filteredUsers = computed<UserResponse[]>(() => {
  const keyword = query.value.trim().toLowerCase()
  return store.items.filter((user) => {
    if (statusFilter.value === 'enabled' && !user.enabled) {
      return false
    }
    if (statusFilter.value === 'disabled' && user.enabled) {
      return false
    }
    if (!keyword) {
      return true
    }
    return [
      user.name,
      user.email,
      user.phone,
      user.role,
      user.organization_name ?? '',
      ...providerNames(user.provider_ids),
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

async function handleRefresh(): Promise<void> {
  await Promise.all([
    store.fetchUsers(),
    organizationStore.fetchOrganizations(),
    providerStore.fetchProviders(),
  ])
}

function handleSaved(user: UserResponse): void {
  if (!user.api_key) {
    return
  }
  issuedKey.value = {
    value: user.api_key,
    resourceLabel: `人员「${user.name}」`,
    providerNames: providerNames(user.provider_ids),
  }
  keyDialogVisible.value = true
}

function openCreate(): void {
  editingUser.value = null
  dialogVisible.value = true
}

function openEdit(user: UserResponse): void {
  editingUser.value = user
  dialogVisible.value = true
}

async function handleToggle(user: UserResponse, value: string | number | boolean): Promise<void> {
  if (typeof value !== 'boolean' || togglingId.value !== null) {
    return
  }
  togglingId.value = user.id
  try {
    const updated = await store.updateUser(user.id, {
      name: user.name,
      email: user.email,
      phone: user.phone,
      role: user.role,
      organization_id: user.organization_id,
      enabled: value,
      provider_ids: [...user.provider_ids],
    })
    ElMessage.success(updated.enabled ? `已启用「${updated.name}」` : `已停用「${updated.name}」`)
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    togglingId.value = null
  }
}

async function handleDelete(user: UserResponse): Promise<void> {
  if (deletingId.value !== null) {
    return
  }
  try {
    await ElMessageBox.confirm(
      `删除「${user.name}」后，其负责的应用将变为未分配负责人，且操作无法恢复。`,
      '删除人员',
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

  deletingId.value = user.id
  try {
    await store.deleteUser(user.id)
    ElMessage.success(`已删除「${user.name}」`)
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    deletingId.value = null
  }
}

onMounted(() => {
  void Promise.all([
    store.fetchUsers(),
    organizationStore.fetchOrganizations(),
    providerStore.fetchProviders(),
  ])
})

watch(
  () => admin.token,
  () => {
    void Promise.all([
      store.fetchUsers(),
      organizationStore.fetchOrganizations(),
      providerStore.fetchProviders(),
    ])
  },
)
</script>

<template>
  <div class="dir-page">
    <section class="dir-head">
      <div class="dir-head__text">
        <div class="dir-eyebrow">
          <span class="dir-eyebrow__dot" />
          PEOPLE DIRECTORY
        </div>
        <h1>人员管理</h1>
        <p>维护网关用户资料、所属组织与角色信息；删除人员时其负责的应用会自动解除负责人绑定。</p>
      </div>
      <div class="dir-head__actions">
        <el-button :icon="Refresh" :loading="store.loading" @click="handleRefresh">刷新</el-button>
        <el-button type="primary" :icon="Plus" @click="openCreate">添加人员</el-button>
      </div>
    </section>

    <section class="dir-stats" aria-label="人员概览">
      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--indigo">
          <el-icon :size="20"><User /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">人员总数</span>
          <strong class="dir-stat-value">{{ totalCount }}</strong>
          <span class="dir-stat-hint">已登记的人员数量</span>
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
            {{ disabledCount > 0 ? `${disabledCount} 个已停用` : '全部人员均处于启用状态' }}
          </span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--rose">
          <el-icon :size="20"><UserFilled /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">未分配组织</span>
          <strong class="dir-stat-value">{{ unassignedCount }}</strong>
          <span class="dir-stat-hint">尚未绑定所属组织的人员</span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--amber">
          <el-icon :size="20"><Clock /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">最近更新</span>
          <strong class="dir-stat-value dir-stat-value--time">{{ lastUpdatedText }}</strong>
          <span class="dir-stat-hint">人员信息变更实时生效</span>
        </div>
      </article>
    </section>

    <section class="dir-panel">
      <div class="dir-toolbar">
        <div class="dir-toolbar-left">
          <el-input
            v-model="query"
            class="dir-search"
            placeholder="搜索姓名、邮箱、角色或组织"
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
          显示 {{ filteredUsers.length }} / {{ totalCount }} 名人员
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

      <div v-if="showSkeleton" class="dir-skeleton" aria-label="正在加载人员列表" aria-busy="true">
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
        <h2>无法加载人员列表</h2>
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
          <el-icon :size="28"><User /></el-icon>
        </span>
        <h2>还没有登记任何人员</h2>
        <p>添加第一个人员后，就可以在应用中选择该人员作为负责人。</p>
        <div class="dir-state-actions">
          <el-button type="primary" :icon="Plus" @click="openCreate">添加第一个人员</el-button>
        </div>
      </div>

      <div v-else-if="filteredUsers.length === 0" class="dir-state dir-state--compact">
        <span class="dir-state-icon dir-state-icon--muted">
          <el-icon :size="26"><Search /></el-icon>
        </span>
        <h2>没有匹配的人员</h2>
        <p>没有找到符合当前搜索词或状态筛选条件的人员。</p>
        <div class="dir-state-actions">
          <el-button :disabled="!isFiltering" @click="clearFilters">清除筛选条件</el-button>
        </div>
      </div>

      <el-table
        v-else
        v-loading="store.loading"
        :data="filteredUsers"
        row-key="id"
        class="dir-table"
        table-layout="fixed"
      >
        <el-table-column label="人员" min-width="230">
          <template #default="{ row }">
            <div class="dir-entity-cell">
              <span class="dir-avatar" :class="avatarTone(row.id)">
                {{ row.name.slice(0, 1).toUpperCase() }}
              </span>
              <div class="dir-entity-text">
                <div class="dir-name-line">
                  <strong>{{ row.name }}</strong>
                </div>
                <span class="dir-subtext" :title="row.email">{{ row.email }}</span>
              </div>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="所属组织" min-width="160">
          <template #default="{ row }">
            <span v-if="row.organization_name" class="dir-name-line">
              <el-icon :size="14" style="color: #94a3b8"><OfficeBuilding /></el-icon>
              <span class="dir-role-tag">{{ row.organization_name }}</span>
            </span>
            <span v-else class="dir-muted-pill">未分配</span>
          </template>
        </el-table-column>

        <el-table-column label="角色" width="110">
          <template #default="{ row }">
            <span class="dir-role-tag">{{ row.role }}</span>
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
        <el-icon :size="16"><User /></el-icon>
        <span>邮箱不区分大小写唯一，用于标识人员。</span>
      </div>
      <div class="dir-footnote-item">
        <el-icon :size="16"><CircleCheck /></el-icon>
        <span>删除人员不会删除其负责的应用，只会解除负责人绑定。</span>
      </div>
      <div class="dir-footnote-item">
        <el-icon :size="16"><Key /></el-icon>
        <span>添加人员会生成独立 API Key（仅展示一次），仅可访问关联供应商下的模型。</span>
      </div>
    </section>

    <UserDialog
      v-model="dialogVisible"
      :user="editingUser"
      :organizations="organizationStore.items"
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
