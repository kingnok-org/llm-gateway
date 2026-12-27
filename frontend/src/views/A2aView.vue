<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  CircleCheck,
  Clock,
  Delete,
  Link,
  Refresh,
  Search,
  Share,
  View,
  WarningFilled,
} from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type { A2aAgentResponse } from '@/api/types'
import A2aAgentDetailDialog from '@/components/A2aAgentDetailDialog.vue'
import { useAdminStore } from '@/stores/admin'
import { useA2aStore } from '@/stores/a2a'
import { formatDateTime } from '@/utils/format'

type StatusFilter = 'all' | 'online' | 'offline'

interface FilterOption {
  value: StatusFilter
  label: string
}

const FILTER_OPTIONS: readonly FilterOption[] = [
  { value: 'all', label: '全部' },
  { value: 'online', label: '在线' },
  { value: 'offline', label: '待清理' },
]

const PAGE_SIZES: number[] = [10, 20, 50]

const store = useA2aStore()
const admin = useAdminStore()

const query = ref('')
const statusFilter = ref<StatusFilter>('all')
const page = ref(1)
const pageSize = ref(10)
const detailVisible = ref(false)
const detailUrl = ref<string | null>(null)
const deletingUrl = ref<string | null>(null)

const totalCount = computed(() => store.status?.total ?? store.items.length)
const onlineCount = computed(() => store.items.filter((item) => item.online).length)
const offlineCount = computed(() => Math.max(0, store.items.length - onlineCount.value))
const onlineTotal = computed(() => store.status?.online ?? onlineCount.value)
const offlineTotal = computed(
  () => store.status?.offline ?? Math.max(0, totalCount.value - onlineTotal.value),
)
const ttlText = computed(() =>
  store.status
    ? `${store.status.max_age_secs}s / ${store.status.prune_interval_secs}s`
    : '--',
)

const filterCounts = computed<Record<StatusFilter, number>>(() => ({
  all: store.items.length,
  online: onlineCount.value,
  offline: offlineCount.value,
}))

const filteredAgents = computed<A2aAgentResponse[]>(() => {
  const keyword = query.value.trim().toLowerCase()
  return store.items.filter((item) => {
    if (statusFilter.value === 'online' && !item.online) {
      return false
    }
    if (statusFilter.value === 'offline' && item.online) {
      return false
    }
    if (!keyword) {
      return true
    }
    const { card } = item
    const haystack = [
      card.name,
      card.description,
      card.url,
      card.protocolVersion ?? '',
      card.preferredTransport ?? '',
      ...card.skills.flatMap((skill) => [
        skill.name,
        skill.description,
        ...(skill.tags ?? []),
      ]),
    ]
      .join(' ')
      .toLowerCase()
    return haystack.includes(keyword)
  })
})

const isFiltering = computed(() => query.value.trim().length > 0 || statusFilter.value !== 'all')
const showSkeleton = computed(() => store.loading && store.items.length === 0)

const agentTotal = computed(() => filteredAgents.value.length)
const pageCount = computed(() => Math.max(1, Math.ceil(agentTotal.value / pageSize.value)))
const pagedAgents = computed<A2aAgentResponse[]>(() => {
  const start = (page.value - 1) * pageSize.value
  return filteredAgents.value.slice(start, start + pageSize.value)
})

const detailAgent = computed(
  () => store.items.find((item) => item.card.url === detailUrl.value) ?? null,
)

watch([query, statusFilter, pageSize], () => {
  page.value = 1
})

watch(pageCount, (count) => {
  if (page.value > count) {
    page.value = count
  }
})

function clearFilters(): void {
  query.value = ''
  statusFilter.value = 'all'
}

function skillCount(agent: A2aAgentResponse): number {
  return agent.card.skills.length
}

function agentRowKey(agent: A2aAgentResponse): string {
  return agent.card.url
}

function capabilityCount(agent: A2aAgentResponse): number {
  return Object.keys(agent.card.capabilities ?? {}).length
}

function openDetail(agent: A2aAgentResponse): void {
  detailUrl.value = agent.card.url
  detailVisible.value = true
}

async function handleRefresh(): Promise<void> {
  await store.refreshAll()
}

async function handleDelete(agent: A2aAgentResponse): Promise<void> {
  if (deletingUrl.value !== null) {
    return
  }
  const name = agent.card.name || agent.card.url
  try {
    await ElMessageBox.confirm(
      `移除「${name}」后，外部 Agent 将无法通过 /registry/agents 被发现；如其客户端仍在运行，下次自动注册会重新出现。`,
      '移除 A2A Agent',
      {
        confirmButtonText: '确认移除',
        cancelButtonText: '取消',
        type: 'warning',
        confirmButtonClass: 'el-button--danger',
      },
    )
  } catch {
    return
  }

  deletingUrl.value = agent.card.url
  try {
    await store.deleteAgent(agent.card.url)
    if (detailUrl.value === agent.card.url) {
      detailVisible.value = false
    }
    ElMessage.success(`已移除「${name}」`)
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    deletingUrl.value = null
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
          A2A AGENT REGISTRY
        </div>
        <h1>A2A 服务</h1>
        <p>
          外部 Agent 可通过公共端点 <code>POST /registry/register</code> 注册或续约自己的
          Agent Card，并通过心跳保持在线；其他 Agent 与网关用户可经
          <code>GET /registry/agents</code>、<code>GET /a2a/agents</code> 发现已注册的
          Agent。超过续约窗口未续约的条目会由后台任务自动清理。
        </p>
      </div>
      <div class="dir-head__actions">
        <el-button :icon="Refresh" :loading="store.loading" @click="handleRefresh">刷新</el-button>
      </div>
    </section>

    <section class="dir-stats" aria-label="A2A 注册中心概览">
      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--indigo">
          <el-icon :size="20"><Share /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">已注册 Agent</span>
          <strong class="dir-stat-value">{{ totalCount }}</strong>
          <span class="dir-stat-hint">通过 <code>/registry/register</code> 登记的端点</span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--emerald">
          <el-icon :size="20"><CircleCheck /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">在线 Agent</span>
          <strong class="dir-stat-value">{{ onlineTotal }}</strong>
          <span class="dir-stat-hint">在续约窗口内注册或发送过心跳</span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--amber">
          <el-icon :size="20"><WarningFilled /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">待清理 Agent</span>
          <strong class="dir-stat-value">{{ offlineTotal }}</strong>
          <span class="dir-stat-hint">已超过续约窗口，等待下次后台清理</span>
        </div>
      </article>

      <article class="dir-stat-card">
        <span class="dir-stat-icon dir-stat-icon--sky">
          <el-icon :size="20"><Clock /></el-icon>
        </span>
        <div class="dir-stat-body">
          <span class="dir-stat-label">续约窗口 / 清理周期</span>
          <strong class="dir-stat-value dir-stat-value--time">{{ ttlText }}</strong>
          <span class="dir-stat-hint">未续约超过 max_age 即清理，每 prune_interval 扫描一次</span>
        </div>
      </article>
    </section>

    <section class="dir-panel">
      <div class="dir-toolbar">
        <div class="dir-toolbar-left">
          <el-input
            v-model="query"
            class="dir-search"
            placeholder="搜索 Agent 名称、描述、端点或技能"
            clearable
            :prefix-icon="Search"
          />
          <div class="dir-filter-pills" role="group" aria-label="按在线状态筛选">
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
          显示 {{ filteredAgents.length }} / {{ totalCount }} 个 A2A Agent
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

      <div v-if="showSkeleton" class="dir-skeleton" aria-label="正在加载 A2A Agent 列表" aria-busy="true">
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
        <h2>无法加载 A2A Agent 列表</h2>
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
          <el-icon :size="28"><Share /></el-icon>
        </span>
        <h2>还没有外部 Agent 注册</h2>
        <p>
          外部 Agent（例如 python_a2a 编写的 Agent 服务）启动后会自动向
          <code>/registry/register</code> 提交 Agent Card 并周期续约，注册成功后即可在此查看、
          检查心跳状态或手动移除。
        </p>
        <div class="dir-state-actions">
          <el-button :icon="Refresh" :loading="store.loading" @click="handleRefresh">
            刷新列表
          </el-button>
        </div>
      </div>

      <div v-else-if="filteredAgents.length === 0" class="dir-state dir-state--compact">
        <span class="dir-state-icon dir-state-icon--muted">
          <el-icon :size="26"><Search /></el-icon>
        </span>
        <h2>没有匹配的 A2A Agent</h2>
        <p>没有找到符合当前搜索词或在线状态筛选条件的 A2A Agent。</p>
        <div class="dir-state-actions">
          <el-button :disabled="!isFiltering" @click="clearFilters">清除筛选条件</el-button>
        </div>
      </div>

      <el-table
        v-else
        v-loading="store.loading"
        :data="pagedAgents"
        :row-key="agentRowKey"
        class="dir-table a2a-agent-table"
        table-layout="fixed"
        @row-click="openDetail"
      >
        <el-table-column label="A2A Agent" min-width="220">
          <template #default="{ row }">
            <div class="dir-entity-cell">
              <span class="dir-avatar dir-avatar--indigo">
                <el-icon :size="18"><Share /></el-icon>
              </span>
              <div class="dir-entity-text">
                <div class="dir-name-line">
                  <button
                    type="button"
                    class="a2a-agent-name"
                    title="点击查看 Agent Card、技能列表与原始 JSON"
                    @click.stop="openDetail(row)"
                  >
                    {{ row.card.name || '未命名 Agent' }}
                  </button>
                </div>
                <span class="dir-subtext" :title="row.card.description">
                  {{ row.card.description || '暂无描述' }}
                </span>
              </div>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="Agent 端点 URL" min-width="210">
          <template #default="{ row }">
            <span class="a2a-endpoint" :title="row.card.url">
              <el-icon :size="12"><Link /></el-icon>
              <span>{{ row.card.url }}</span>
            </span>
          </template>
        </el-table-column>

        <el-table-column label="技能" width="96" align="center">
          <template #default="{ row }">
            <span v-if="skillCount(row) > 0" class="a2a-skill-count">
              {{ skillCount(row) }} 个技能
            </span>
            <span v-else class="dir-muted-pill">未声明</span>
          </template>
        </el-table-column>

        <el-table-column label="协议 / 传输" width="134">
          <template #default="{ row }">
            <div class="a2a-protocol">
              <strong>{{ row.card.protocolVersion || '0.3.0' }}</strong>
              <small>{{ row.card.preferredTransport || 'JSONRPC' }}</small>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="最近心跳" width="156">
          <template #default="{ row }">
            <div class="a2a-heartbeat">
              <span>{{ formatDateTime(row.last_seen) }}</span>
              <small>{{ row.last_seen_secs_ago }}s 前 · {{ capabilityCount(row) }} 项能力</small>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="状态" width="118" align="center">
          <template #default="{ row }">
            <div class="a2a-status-cell">
              <span class="a2a-status-tag" :class="row.online ? 'is-online' : 'is-offline'">
                {{ row.online ? '在线' : '待清理' }}
              </span>
              <small :class="row.online ? 'is-online-text' : 'is-offline-text'">
                {{ row.online ? `${row.expires_in_secs}s 后续约到期` : '已超过续约窗口' }}
              </small>
            </div>
          </template>
        </el-table-column>

        <el-table-column label="操作" width="152" align="right">
          <template #default="{ row }">
            <div class="dir-actions" @click.stop>
              <el-button link type="primary" size="small" :icon="View" @click="openDetail(row)">
                详情
              </el-button>
              <el-button
                link
                type="danger"
                size="small"
                :icon="Delete"
                :loading="deletingUrl === row.card.url"
                :disabled="deletingUrl !== null && deletingUrl !== row.card.url"
                @click="handleDelete(row)"
              >
                移除
              </el-button>
            </div>
          </template>
        </el-table-column>
      </el-table>

      <div v-if="filteredAgents.length > 0" class="a2a-pagination">
        <el-pagination
          v-model:current-page="page"
          v-model:page-size="pageSize"
          :page-sizes="PAGE_SIZES"
          :total="agentTotal"
          layout="total, sizes, prev, pager, next"
          background
        />
      </div>
    </section>

    <section class="a2a-guide">
      <div class="a2a-guide__head">
        <span class="dir-stat-icon dir-stat-icon--indigo">
          <el-icon :size="19"><Share /></el-icon>
        </span>
        <div>
          <strong>外部 Agent 接入注册中心</strong>
          <p>
            以下公共端点无需管理员令牌或网关 API Key，供外部 Agent 注册、续约、注销与发现；
            <code>python_a2a</code> 的 <code>DiscoveryClient</code> 可直接对接，Agent 启动后会自动注册并按周期续约。
          </p>
        </div>
      </div>
      <div class="a2a-guide__grid">
        <div class="a2a-guide__item">
          <code>POST /registry/register</code>
          <span>
            提交 Agent Card（<code>url</code> 必填且为 http(s) 地址）。同一 URL 重复提交会覆盖卡片并刷新
            <code>last_seen</code>，未提供 <code>skills[].id</code> 时由注册中心自动生成。
          </span>
        </div>
        <div class="a2a-guide__item">
          <code>POST /registry/heartbeat</code>
          <span>
            请求体 <code>{"url": "..."}</code> 刷新心跳；未注册 URL 返回 404，缺少 URL 返回 400。
          </span>
        </div>
        <div class="a2a-guide__item">
          <code>POST /registry/unregister</code>
          <span>
            请求体 <code>{"url": "..."}</code> 主动注销；URL 不存在时仍返回 200 且
            <code>success: false</code>。
          </span>
        </div>
        <div class="a2a-guide__item">
          <code>GET /registry/agents</code>
          <span>
            返回已注册 Agent Card 的 JSON 数组（按最近心跳倒序）；兼容入口
            <code>GET /a2a/agents</code> 返回 <code>{"agents": [...]}</code>。
          </span>
        </div>
        <div class="a2a-guide__item">
          <code>GET /registry/agents/{url}</code>
          <span>
            将 Agent URL 进行 URL 编码后按端点查询单个卡片；未找到返回 404
            <code>{"error": "Agent not found"}</code>。
          </span>
        </div>
        <div class="a2a-guide__item">
          <code>GET /.well-known/agent.json</code>
          <span>
            返回注册中心自身的 Agent Card（同时提供 <code>/a2a/agent.json</code> 与
            <code>/agent.json</code>），以及 <code>/a2a/health</code>、<code>/a2a/metadata</code>。
          </span>
        </div>
      </div>
      <pre class="a2a-guide__code"># 注册或续约（同一 URL 重复提交会更新 Agent Card）
curl -X POST "$GATEWAY_URL/registry/register" \
  -H "Content-Type: application/json" \
  -d '{
    "name": "MathAgent",
    "description": "数学计算 Agent",
    "url": "http://localhost:5001",
    "skills": [{ "name": "add", "description": "计算两个整数之和" }]
  }'

# 心跳续约 / 发现 / 注销
curl -X POST "$GATEWAY_URL/registry/heartbeat" -H "Content-Type: application/json" -d '{"url":"http://localhost:5001"}'
curl "$GATEWAY_URL/registry/agents"
curl -X POST "$GATEWAY_URL/registry/unregister" -H "Content-Type: application/json" -d '{"url":"http://localhost:5001"}'</pre>
    </section>

    <section class="dir-footnote">
      <div class="dir-footnote-item">
        <el-icon :size="16"><Clock /></el-icon>
        <span>
          注册表保存在网关进程内存中，重启后需由外部 Agent 重新注册（python_a2a 客户端会自动周期注册）。
        </span>
      </div>
      <div class="dir-footnote-item">
        <el-icon :size="16"><CircleCheck /></el-icon>
        <span>
          <code>GATEWAY_A2A_MAX_AGE_SECS</code>（默认 45）与
          <code>GATEWAY_A2A_PRUNE_INTERVAL_SECS</code>（默认 15）分别控制续约窗口与后台清理周期。
        </span>
      </div>
      <div class="dir-footnote-item">
        <el-icon :size="16"><WarningFilled /></el-icon>
        <span>公共注册与发现端点不要求鉴权；后台管理接口 <code>/api/v1/a2a/*</code> 仍受管理员令牌保护。</span>
      </div>
    </section>

    <A2aAgentDetailDialog v-model="detailVisible" :agent="detailAgent" />
  </div>
</template>

<style scoped>
.a2a-agent-table :deep(.el-table__row) {
  cursor: pointer;
}

.a2a-agent-name {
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

.a2a-agent-name:hover,
.a2a-agent-name:focus-visible {
  color: #4f46e5;
  text-decoration: underline;
  text-underline-offset: 2px;
}

.a2a-endpoint {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  max-width: 100%;
  min-width: 0;
  font-size: 11.5px;
  color: #64748b;
}

.a2a-endpoint .el-icon {
  flex-shrink: 0;
  color: #94a3b8;
}

.a2a-endpoint span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
}

.a2a-skill-count {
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
}

.a2a-protocol {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.a2a-protocol strong {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  font-weight: 600;
  color: #334155;
}

.a2a-protocol small {
  font-size: 10.5px;
  letter-spacing: 0.02em;
  color: #94a3b8;
}

.a2a-heartbeat {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.a2a-heartbeat span {
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
  color: #475569;
  white-space: nowrap;
}

.a2a-heartbeat small {
  font-size: 10.5px;
  color: #94a3b8;
  white-space: nowrap;
}

.a2a-status-cell {
  display: inline-flex;
  flex-direction: column;
  align-items: center;
  gap: 3px;
}

.a2a-status-tag {
  display: inline-block;
  padding: 2px 9px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  line-height: 1.5;
  white-space: nowrap;
}

.a2a-status-tag.is-online {
  background: #ecfdf5;
  color: #047857;
}

.a2a-status-tag.is-offline {
  background: #fffbeb;
  color: #b45309;
}

.a2a-status-cell small {
  font-size: 10.5px;
  white-space: nowrap;
}

.a2a-status-cell small.is-online-text {
  color: #059669;
}

.a2a-status-cell small.is-offline-text {
  color: #d97706;
}

.a2a-pagination {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  padding: 12px 16px;
  border-top: 1px solid #eef2f7;
  background: #fff;
}

.a2a-pagination :deep(.el-pagination) {
  flex-wrap: wrap;
  row-gap: 8px;
}

.a2a-guide {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px 20px;
  border: 1px solid #e8edf4;
  border-radius: 16px;
  background: #fff;
  box-shadow: 0 1px 2px rgba(15, 23, 42, 0.03);
}

.a2a-guide__head {
  display: flex;
  align-items: flex-start;
  gap: 11px;
}

.a2a-guide__head > div {
  min-width: 0;
}

.a2a-guide__head strong {
  font-size: 13.5px;
  font-weight: 650;
  color: #0f172a;
}

.a2a-guide__head p {
  margin: 4px 0 0;
  font-size: 12px;
  line-height: 1.65;
  color: #64748b;
}

.a2a-guide code,
.dir-head code {
  padding: 1px 5px;
  border-radius: 5px;
  background: #f1f5f9;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 0.92em;
}

.a2a-guide__grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

.a2a-guide__item {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 11px 12px;
  border: 1px solid #eef2f7;
  border-radius: 10px;
  background: #f8fafc;
}

.a2a-guide__item > code {
  align-self: flex-start;
  background: #eef2ff;
  color: #3730a3;
  font-size: 11px;
  font-weight: 600;
}

.a2a-guide__item span {
  font-size: 11.5px;
  line-height: 1.6;
  color: #64748b;
}

.a2a-guide__item span code {
  background: transparent;
  padding: 0;
  color: #0f766e;
  font-size: 0.94em;
}

.a2a-guide__code {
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

.dir-state p code,
.dir-footnote-item code {
  padding: 1px 5px;
  border-radius: 5px;
  background: #f1f5f9;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 0.92em;
}

.dir-footnote-item code {
  white-space: nowrap;
}

@media (max-width: 1120px) {
  .a2a-guide__grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
