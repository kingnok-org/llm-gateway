<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { CopyDocument, Link, Share, VideoPlay } from '@element-plus/icons-vue'

import { invokeA2aAgent } from '@/api/a2a'
import { getErrorMessage } from '@/api/client'
import type { A2aAgentResponse, A2aInvokeResponse, AgentSkill } from '@/api/types'
import { formatDateTime } from '@/utils/format'

type DetailTab = 'info' | 'invoke'
type CardViewMode = 'card' | 'json'
type ResultViewMode = 'pretty' | 'json'

interface SkillExample {
  key: string
  skillName: string
  text: string
}

interface CapabilityView {
  key: string
  label: string
  enabled: boolean
  text: string
}

interface ProviderView {
  name: string
  url: string
}

interface ResultPartView {
  key: string
  type: string
  text: string
}

interface ResultArtifactView {
  key: string
  name: string
  description: string
  parts: ResultPartView[]
}

interface ResultMessageView {
  role: string
  parts: ResultPartView[]
}

interface ResultMetaEntry {
  key: string
  value: string
}

interface InvokeResultView {
  taskId: string
  sessionId: string
  contextId: string
  state: string
  timestamp: string
  statusMessage: string
  artifacts: ResultArtifactView[]
  message: ResultMessageView | null
  metadata: ResultMetaEntry[]
  empty: boolean
}

const CAPABILITY_LABELS: Record<string, string> = {
  streaming: '流式输出',
  pushNotifications: '推送通知',
  stateTransitionHistory: '状态变更历史',
}

const DEFAULT_TIMEOUT_SECS = 60
const MIN_TIMEOUT_SECS = 1
const MAX_TIMEOUT_SECS = 600

const props = defineProps<{
  modelValue: boolean
  agent: A2aAgentResponse | null
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
}>()

const activeTab = ref<DetailTab>('info')
const cardViewMode = ref<CardViewMode>('card')
const resultViewMode = ref<ResultViewMode>('pretty')

const copied = ref(false)
let copiedTimer: number | undefined

const resultCopied = ref(false)
let resultCopiedTimer: number | undefined

const invoking = ref(false)
const invokeMessage = ref('')
const invokeTimeoutSecs = ref<number>(DEFAULT_TIMEOUT_SECS)
const invokeResult = ref<A2aInvokeResponse | null>(null)
const invokeError = ref<string | null>(null)
let invokeSequence = 0

const visible = computed({
  get: () => props.modelValue,
  set: (value: boolean) => emit('update:modelValue', value),
})

const cardJson = computed(() => JSON.stringify(props.agent?.card ?? {}, null, 2))
const skills = computed<AgentSkill[]>(() => props.agent?.card.skills ?? [])
const defaultInputModes = computed(
  () => props.agent?.card.defaultInputModes?.join(', ') || 'text/plain',
)
const defaultOutputModes = computed(
  () => props.agent?.card.defaultOutputModes?.join(', ') || 'text/plain',
)
const inputModes = computed(() => props.agent?.card.defaultInputModes ?? [])
const outputModes = computed(() => props.agent?.card.defaultOutputModes ?? [])

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function asString(value: unknown): string {
  return typeof value === 'string' ? value : ''
}

function asArray(value: unknown): unknown[] {
  return Array.isArray(value) ? value : []
}

function formatInlineValue(value: unknown): string {
  if (typeof value === 'string') {
    return value
  }
  if (typeof value === 'number' || typeof value === 'boolean') {
    return String(value)
  }
  if (value === null || value === undefined) {
    return '--'
  }
  try {
    return JSON.stringify(value)
  } catch {
    return String(value)
  }
}

const capabilityEntries = computed<CapabilityView[]>(() => {
  const capabilities = props.agent?.card.capabilities ?? {}
  return Object.entries(capabilities).map(([key, value]) => ({
    key,
    label: CAPABILITY_LABELS[key] ?? key,
    enabled: typeof value === 'boolean' ? value : Boolean(value),
    text:
      typeof value === 'boolean'
        ? value
          ? '支持'
          : '未启用'
        : formatInlineValue(value),
  }))
})

const providerView = computed<ProviderView | null>(() => {
  const provider = props.agent?.card.provider
  if (provider === null || provider === undefined) {
    return null
  }
  if (typeof provider === 'string') {
    return { name: provider, url: '' }
  }
  if (isRecord(provider)) {
    const name =
      asString(provider.organization) ||
      asString(provider.name) ||
      asString(provider.organizationUrl)
    const url = asString(provider.url) || asString(provider.organizationUrl)
    if (name || url) {
      return { name: name || url, url }
    }
  }
  return { name: formatInlineValue(provider), url: '' }
})

const documentationUrl = computed(() => {
  const url = props.agent?.card.documentationUrl
  return url && /^https?:\/\//i.test(url) ? url : ''
})

function describeAuthScheme(value: unknown): string {
  if (typeof value === 'string') {
    return value
  }
  if (isRecord(value)) {
    return (
      asString(value.scheme) ||
      asString(value.type) ||
      asString(value.name) ||
      formatInlineValue(value)
    )
  }
  return formatInlineValue(value)
}

const authenticationText = computed(() => {
  const authentication = props.agent?.card.authentication
  if (authentication === null || authentication === undefined) {
    return ''
  }
  if (typeof authentication === 'string') {
    return authentication
  }
  if (isRecord(authentication)) {
    const schemes = asArray(authentication.schemes).map(describeAuthScheme).filter(Boolean)
    if (schemes.length > 0) {
      return schemes.join(' · ')
    }
    const keys = Object.keys(authentication)
    if (keys.length > 0) {
      return keys.join(' · ')
    }
  }
  return formatInlineValue(authentication)
})

const allSkillExamples = computed<SkillExample[]>(() => {
  const items: SkillExample[] = []
  for (const skill of skills.value) {
    for (const example of skill.examples ?? []) {
      const text = example.trim()
      if (!text) {
        continue
      }
      items.push({
        key: `${skill.id || skill.name}-${items.length}`,
        skillName: skill.name || '示例',
        text,
      })
    }
  }
  return items
})

const invokeResultJson = computed(() => {
  const result = invokeResult.value
  if (!result?.ok) {
    return ''
  }
  return JSON.stringify(result.result ?? {}, null, 2)
})

function parsePart(raw: unknown, fallbackKey: string): ResultPartView {
  if (!isRecord(raw)) {
    return { key: fallbackKey, type: '', text: formatInlineValue(raw) }
  }
  let text = ''
  if (typeof raw.text === 'string') {
    text = raw.text
  } else if (typeof raw.content === 'string') {
    text = raw.content
  } else if (typeof raw.data === 'string') {
    text = raw.data
  } else if (raw.data !== undefined) {
    text = JSON.stringify(raw.data, null, 2)
  } else {
    text = formatInlineValue(raw)
  }
  const type =
    asString(raw.type) ||
    asString(raw.kind) ||
    asString(raw.mimeType) ||
    asString(raw.mediaType)
  return { key: `${fallbackKey}-${type}`, type, text }
}

function parseParts(raw: unknown): ResultPartView[] {
  return asArray(raw).map((part, index) => parsePart(part, `part-${index}`))
}

function parseMessage(raw: unknown): ResultMessageView | null {
  if (!isRecord(raw)) {
    return null
  }
  const role = asString(raw.role)
  const parts = parseParts(raw.parts)
  if (!role && parts.length === 0) {
    return null
  }
  return { role: role || 'message', parts }
}

function messageToText(message: ResultMessageView | null): string {
  if (!message) {
    return ''
  }
  return message.parts
    .map((part) => part.text.trim())
    .filter(Boolean)
    .join('\n')
}

function parseArtifacts(raw: unknown): ResultArtifactView[] {
  return asArray(raw)
    .filter(isRecord)
    .map((artifact, index) => ({
      key: asString(artifact.artifactId) || `artifact-${index}`,
      name:
        asString(artifact.name) ||
        asString(artifact.artifactName) ||
        `产物 ${index + 1}`,
      description: asString(artifact.description),
      parts: parseParts(artifact.parts),
    }))
}

function parseMetaEntries(raw: unknown): ResultMetaEntry[] {
  if (!isRecord(raw)) {
    return []
  }
  return Object.entries(raw).map(([key, value]) => ({
    key,
    value: formatInlineValue(value),
  }))
}

const invokeResultView = computed<InvokeResultView | null>(() => {
  const response = invokeResult.value
  if (!response?.ok) {
    return null
  }
  const raw = response.result
  if (!isRecord(raw)) {
    return {
      taskId: '',
      sessionId: '',
      contextId: '',
      state: asString(response.state),
      timestamp: '',
      statusMessage: '',
      artifacts: [],
      message: null,
      metadata: [],
      empty: raw === null || raw === undefined,
    }
  }
  const status = isRecord(raw.status) ? raw.status : null
  const statusMessageRaw = status?.message
  let statusMessage = ''
  if (typeof statusMessageRaw === 'string') {
    statusMessage = statusMessageRaw
  } else {
    statusMessage = messageToText(parseMessage(statusMessageRaw))
  }
  const message = parseMessage(raw.message) ?? parseMessage(raw)
  const artifacts = parseArtifacts(raw.artifacts)
  const metadata = parseMetaEntries(raw.metadata)
  const view: InvokeResultView = {
    taskId: asString(raw.id) || asString(raw.taskId),
    sessionId: asString(raw.sessionId),
    contextId: asString(raw.contextId),
    state: asString(status?.state) || asString(raw.state) || asString(response.state),
    timestamp: asString(status?.timestamp) || asString(raw.timestamp),
    statusMessage,
    artifacts,
    message,
    metadata,
    empty: false,
  }
  view.empty =
    !view.taskId &&
    !view.sessionId &&
    !view.contextId &&
    !view.state &&
    !view.timestamp &&
    !view.statusMessage &&
    view.artifacts.length === 0 &&
    !view.message &&
    view.metadata.length === 0 &&
    Object.keys(raw).length === 0
  return view
})

const invokeResultHasPrettyDetails = computed(() => Boolean(invokeResultView.value && !invokeResultView.value.empty))

const canInvoke = computed(() => invokeMessage.value.trim().length > 0 && !invoking.value)

const invokeSucceeded = computed(() => {
  const result = invokeResult.value
  if (!result?.ok) {
    return false
  }
  return result.state?.toLowerCase() !== 'failed'
})

function clearTimer(timer: number | undefined): undefined {
  if (timer !== undefined) {
    window.clearTimeout(timer)
  }
  return undefined
}

function resetCopyState(): void {
  copied.value = false
  copiedTimer = clearTimer(copiedTimer)
  resultCopied.value = false
  resultCopiedTimer = clearTimer(resultCopiedTimer)
}

function resetInvokeState(): void {
  invokeSequence += 1
  invoking.value = false
  invokeMessage.value = ''
  invokeTimeoutSecs.value = DEFAULT_TIMEOUT_SECS
  invokeResult.value = null
  invokeError.value = null
}

watch(
  [() => props.modelValue, () => props.agent?.card.url],
  ([open]) => {
    resetCopyState()
    resetInvokeState()
    cardViewMode.value = 'card'
    resultViewMode.value = 'pretty'
    if (open) {
      activeTab.value = 'info'
    }
  },
)

onUnmounted(() => {
  invokeSequence += 1
  copiedTimer = clearTimer(copiedTimer)
  resultCopiedTimer = clearTimer(resultCopiedTimer)
})

async function handleCopyJson(): Promise<void> {
  try {
    await navigator.clipboard.writeText(cardJson.value)
    copied.value = true
    ElMessage.success('Agent Card JSON 已复制')
    copiedTimer = clearTimer(copiedTimer)
    copiedTimer = window.setTimeout(() => {
      copied.value = false
      copiedTimer = undefined
    }, 2000)
  } catch {
    ElMessage.error('复制失败，请手动选中 JSON 后复制')
  }
}

async function handleCopyResult(): Promise<void> {
  if (!invokeResultJson.value) {
    return
  }
  try {
    await navigator.clipboard.writeText(invokeResultJson.value)
    resultCopied.value = true
    ElMessage.success('结果 JSON 已复制')
    resultCopiedTimer = clearTimer(resultCopiedTimer)
    resultCopiedTimer = window.setTimeout(() => {
      resultCopied.value = false
      resultCopiedTimer = undefined
    }, 2000)
  } catch {
    ElMessage.error('复制失败，请手动选中 JSON 后复制')
  }
}

function useExample(example: SkillExample): void {
  if (invoking.value) {
    return
  }
  invokeMessage.value = example.text
}

async function handleInvoke(): Promise<void> {
  const agentUrl = props.agent?.card.url
  if (!agentUrl) {
    return
  }
  const message = invokeMessage.value.trim()
  if (!message) {
    ElMessage.warning('请输入测试消息')
    return
  }
  const rawTimeout = Number.isFinite(invokeTimeoutSecs.value)
    ? Math.round(invokeTimeoutSecs.value)
    : DEFAULT_TIMEOUT_SECS
  const timeoutSecs = Math.min(MAX_TIMEOUT_SECS, Math.max(MIN_TIMEOUT_SECS, rawTimeout))

  const sequence = ++invokeSequence
  invoking.value = true
  invokeResult.value = null
  invokeError.value = null
  resultViewMode.value = 'pretty'
  resultCopied.value = false
  resultCopiedTimer = clearTimer(resultCopiedTimer)
  try {
    const response = await invokeA2aAgent(agentUrl, {
      message,
      timeout_secs: timeoutSecs,
    })
    if (sequence !== invokeSequence) {
      return
    }
    invokeResult.value = response
    if (!response.ok || response.state?.toLowerCase() === 'failed') {
      ElMessage.warning(response.message)
    } else {
      ElMessage.success(response.message)
    }
  } catch (caught: unknown) {
    if (sequence !== invokeSequence) {
      return
    }
    const errorMessage = getErrorMessage(caught)
    invokeError.value = errorMessage
    ElMessage.error(errorMessage)
  } finally {
    if (sequence === invokeSequence) {
      invoking.value = false
    }
  }
}

function skillExamples(skill: AgentSkill): string[] {
  return skill.examples ?? []
}

function skillTags(skill: AgentSkill): string[] {
  return skill.tags ?? []
}

function skillInputModes(skill: AgentSkill): string {
  return skill.inputModes?.join(', ') || 'text/plain'
}

function skillOutputModes(skill: AgentSkill): string {
  return skill.outputModes?.join(', ') || 'text/plain'
}
</script>

<template>
  <el-dialog
    v-model="visible"
    width="780px"
    align-center
    append-to-body
    destroy-on-close
    class="a2a-detail-dialog"
  >
    <template #header>
      <div class="a2a-detail-heading">
        <span class="a2a-detail-heading__icon">
          <el-icon :size="20"><Share /></el-icon>
        </span>
        <div class="a2a-detail-heading__text">
          <h3>{{ agent?.card.name || '未命名 Agent' }}</h3>
          <p>{{ agent?.card.description || '暂无描述' }}</p>
        </div>
        <span
          v-if="agent"
          class="a2a-status-tag"
          :class="agent.online ? 'is-online' : 'is-offline'"
        >
          {{ agent.online ? '在线' : '等待清理' }}
        </span>
      </div>
    </template>

    <div v-if="agent" class="a2a-detail-body">
      <el-tabs v-model="activeTab" class="a2a-detail-tabs">
        <el-tab-pane label="基础信息" name="info">
          <div class="a2a-tab-panel">
            <div class="a2a-detail-endpoint">
              <span class="a2a-detail-label">Agent 端点 URL</span>
              <code>{{ agent.card.url || '--' }}</code>
            </div>

            <div class="a2a-detail-grid">
              <div class="a2a-detail-cell">
                <span class="a2a-detail-label">Agent 版本</span>
                <strong>v{{ agent.card.version || '1.0.0' }}</strong>
              </div>
              <div class="a2a-detail-cell">
                <span class="a2a-detail-label">A2A 协议版本</span>
                <strong>{{ agent.card.protocolVersion || '0.3.0' }}</strong>
              </div>
              <div class="a2a-detail-cell">
                <span class="a2a-detail-label">首选传输</span>
                <strong>{{ agent.card.preferredTransport || 'JSONRPC' }}</strong>
              </div>
              <div class="a2a-detail-cell">
                <span class="a2a-detail-label">技能数量</span>
                <strong>{{ skills.length }} 个</strong>
              </div>
              <div class="a2a-detail-cell">
                <span class="a2a-detail-label">首次注册</span>
                <strong class="is-time">{{ formatDateTime(agent.registered_at) }}</strong>
              </div>
              <div class="a2a-detail-cell">
                <span class="a2a-detail-label">最近心跳</span>
                <strong class="is-time">{{ formatDateTime(agent.last_seen) }}</strong>
                <small>{{ agent.last_seen_secs_ago }}s 前</small>
              </div>
              <div class="a2a-detail-cell">
                <span class="a2a-detail-label">续约剩余时间</span>
                <strong :class="agent.online ? 'is-online-text' : 'is-offline-text'">
                  {{ agent.online ? `${agent.expires_in_secs}s` : '已超过续约窗口' }}
                </strong>
              </div>
              <div class="a2a-detail-cell">
                <span class="a2a-detail-label">默认输入 / 输出模态</span>
                <strong class="is-modes">
                  {{ defaultInputModes }} → {{ defaultOutputModes }}
                </strong>
              </div>
            </div>

            <div class="a2a-detail-section">
              <div class="a2a-detail-section__head">
                <strong>技能列表</strong>
                <span>{{ skills.length }} 个声明技能</span>
              </div>
              <ul v-if="skills.length > 0" class="a2a-skill-list">
                <li
                  v-for="(skill, index) in skills"
                  :key="skill.id || `${skill.name}-${index}`"
                >
                  <div class="a2a-skill-head">
                    <strong>{{ skill.name || '未命名技能' }}</strong>
                    <span v-if="skill.id" class="a2a-skill-id">{{ skill.id }}</span>
                  </div>
                  <p>{{ skill.description || '暂无技能描述' }}</p>
                  <div v-if="skillTags(skill).length > 0" class="a2a-skill-tags">
                    <span v-for="tag in skillTags(skill)" :key="tag">{{ tag }}</span>
                  </div>
                  <div class="a2a-skill-modes">
                    <span>输入：{{ skillInputModes(skill) }}</span>
                    <span>输出：{{ skillOutputModes(skill) }}</span>
                  </div>
                  <ul v-if="skillExamples(skill).length > 0" class="a2a-skill-examples">
                    <li v-for="example in skillExamples(skill)" :key="example">
                      {{ example }}
                    </li>
                  </ul>
                </li>
              </ul>
              <p v-else class="a2a-detail-empty">该 Agent 未在 Agent Card 中声明任何技能。</p>
            </div>

            <div class="a2a-card-block">
              <div class="a2a-detail-json-head a2a-card-block__head">
                <div>
                  <strong>Agent Card</strong>
                  <span>外部 Agent 通过 <code>/registry/register</code> 提交的完整卡片</span>
                </div>
                <div class="a2a-card-block__tools">
                  <div class="a2a-view-switch" role="group" aria-label="Agent Card 展示模式">
                    <button
                      type="button"
                      class="a2a-view-switch__btn"
                      :class="{ 'is-active': cardViewMode === 'card' }"
                      :aria-pressed="cardViewMode === 'card'"
                      @click="cardViewMode = 'card'"
                    >
                      卡片视图
                    </button>
                    <button
                      type="button"
                      class="a2a-view-switch__btn"
                      :class="{ 'is-active': cardViewMode === 'json' }"
                      :aria-pressed="cardViewMode === 'json'"
                      @click="cardViewMode = 'json'"
                    >
                      JSON
                    </button>
                  </div>
                  <el-button
                    v-if="cardViewMode === 'json'"
                    size="small"
                    :icon="CopyDocument"
                    @click="handleCopyJson"
                  >
                    {{ copied ? '已复制' : '复制 JSON' }}
                  </el-button>
                </div>
              </div>

              <div v-if="cardViewMode === 'card'" class="a2a-card-preview">
                <div class="a2a-card-preview__hero">
                  <span class="a2a-card-preview__avatar">
                    <el-icon :size="24"><Share /></el-icon>
                  </span>
                  <div class="a2a-card-preview__identity">
                    <div class="a2a-card-preview__title-row">
                      <h4>{{ agent.card.name || '未命名 Agent' }}</h4>
                      <span class="a2a-card-preview__chip">
                        v{{ agent.card.version || '1.0.0' }}
                      </span>
                      <span class="a2a-card-preview__chip is-protocol">
                        A2A {{ agent.card.protocolVersion || '0.3.0' }}
                      </span>
                    </div>
                    <p>{{ agent.card.description || '暂无描述' }}</p>
                    <div class="a2a-card-preview__endpoint">
                      <el-icon :size="13"><Link /></el-icon>
                      <code>{{ agent.card.url || '--' }}</code>
                    </div>
                  </div>
                </div>

                <div class="a2a-card-preview__facts">
                  <div class="a2a-card-preview__fact">
                    <span>协议版本</span>
                    <strong>{{ agent.card.protocolVersion || '0.3.0' }}</strong>
                  </div>
                  <div class="a2a-card-preview__fact">
                    <span>传输方式</span>
                    <strong>{{ agent.card.preferredTransport || 'JSONRPC' }}</strong>
                  </div>
                  <div class="a2a-card-preview__fact">
                    <span>技能数量</span>
                    <strong>{{ skills.length }} 个</strong>
                  </div>
                  <div class="a2a-card-preview__fact">
                    <span>当前状态</span>
                    <strong :class="agent.online ? 'is-online-text' : 'is-offline-text'">
                      {{ agent.online ? '在线' : '等待清理' }}
                    </strong>
                  </div>
                </div>

                <div class="a2a-card-preview__section">
                  <div class="a2a-card-preview__section-title">
                    <strong>能力声明</strong>
                    <span>{{ capabilityEntries.length }} 项</span>
                  </div>
                  <div class="a2a-capability-list">
                    <span
                      v-for="capability in capabilityEntries"
                      :key="capability.key"
                      class="a2a-capability-chip"
                      :class="capability.enabled ? 'is-on' : 'is-off'"
                    >
                      <i class="a2a-capability-dot" />
                      {{ capability.label }}
                      <em>{{ capability.text }}</em>
                    </span>
                    <span
                      v-if="capabilityEntries.length === 0"
                      class="a2a-card-preview__muted"
                    >
                      未声明能力
                    </span>
                  </div>
                </div>

                <div class="a2a-card-preview__grid">
                  <div class="a2a-card-preview__cell">
                    <span class="a2a-detail-label">默认输入模态</span>
                    <div class="a2a-mode-chips">
                      <code v-for="mode in inputModes" :key="mode">{{ mode }}</code>
                      <span v-if="inputModes.length === 0" class="a2a-card-preview__muted">
                        text/plain
                      </span>
                    </div>
                  </div>
                  <div class="a2a-card-preview__cell">
                    <span class="a2a-detail-label">默认输出模态</span>
                    <div class="a2a-mode-chips">
                      <code v-for="mode in outputModes" :key="mode">{{ mode }}</code>
                      <span
                        v-if="outputModes.length === 0"
                        class="a2a-card-preview__muted"
                      >
                        text/plain
                      </span>
                    </div>
                  </div>
                  <div v-if="providerView" class="a2a-card-preview__cell">
                    <span class="a2a-detail-label">提供方</span>
                    <strong>{{ providerView.name }}</strong>
                    <a
                      v-if="providerView.url"
                      class="a2a-card-preview__link"
                      :href="providerView.url"
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      {{ providerView.url }}
                    </a>
                  </div>
                  <div v-if="documentationUrl" class="a2a-card-preview__cell">
                    <span class="a2a-detail-label">文档地址</span>
                    <a
                      class="a2a-card-preview__link"
                      :href="documentationUrl"
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      {{ documentationUrl }}
                    </a>
                  </div>
                  <div v-if="authenticationText" class="a2a-card-preview__cell">
                    <span class="a2a-detail-label">认证提示</span>
                    <strong>{{ authenticationText }}</strong>
                  </div>
                </div>

                <div v-if="skills.length > 0" class="a2a-card-preview__section">
                  <div class="a2a-card-preview__section-title">
                    <strong>技能一览</strong>
                    <span>{{ skills.length }} 个</span>
                  </div>
                  <div class="a2a-card-skill-grid">
                    <div
                      v-for="(skill, index) in skills"
                      :key="skill.id || `${skill.name}-${index}`"
                      class="a2a-card-skill"
                    >
                      <div class="a2a-card-skill__head">
                        <strong>{{ skill.name || '未命名技能' }}</strong>
                        <span v-if="skill.id">{{ skill.id }}</span>
                      </div>
                      <p>{{ skill.description || '暂无技能描述' }}</p>
                      <div v-if="skillTags(skill).length > 0" class="a2a-skill-tags">
                        <span v-for="tag in skillTags(skill)" :key="tag">{{ tag }}</span>
                      </div>
                    </div>
                  </div>
                </div>
              </div>

              <pre v-else class="a2a-detail-json">{{ cardJson }}</pre>
            </div>
          </div>
        </el-tab-pane>

        <el-tab-pane label="调用测试" name="invoke">
          <div class="a2a-tab-panel">
            <p class="a2a-invoke-intro">
              通过网关直接向该 Agent 发送一条文本消息进行测试；网关会优先调用
              <code>/tasks/send</code>，不兼容时自动回退到 A2A 标准的
              <code>message/send</code>。
            </p>

            <div class="a2a-invoke-section">
              <div class="a2a-invoke-head">
                <strong>测试消息</strong>
                <span>作为用户消息（role=user）发送给 Agent</span>
              </div>
              <el-input
                v-model="invokeMessage"
                type="textarea"
                :rows="4"
                maxlength="4000"
                show-word-limit
                resize="vertical"
                placeholder="输入要发送给 Agent 的消息，例如：1 + 2 等于几"
                :disabled="invoking"
              />
              <div v-if="allSkillExamples.length > 0" class="a2a-invoke-examples">
                <span class="a2a-invoke-examples__label">技能示例：</span>
                <button
                  v-for="example in allSkillExamples"
                  :key="example.key"
                  type="button"
                  class="a2a-example-chip"
                  :title="`来自技能「${example.skillName}」`"
                  :disabled="invoking"
                  @click="useExample(example)"
                >
                  {{ example.text }}
                </button>
              </div>
            </div>

            <div class="a2a-invoke-controls">
              <label class="a2a-invoke-timeout">
                <span>超时时间（秒）</span>
                <el-input-number
                  v-model="invokeTimeoutSecs"
                  :min="MIN_TIMEOUT_SECS"
                  :max="MAX_TIMEOUT_SECS"
                  :step="10"
                  size="small"
                  controls-position="right"
                  :disabled="invoking"
                />
              </label>
              <el-button
                type="primary"
                :icon="VideoPlay"
                :loading="invoking"
                :disabled="!canInvoke"
                @click="handleInvoke"
              >
                {{ invoking ? '调用中...' : '调用 Agent 测试' }}
              </el-button>
            </div>

            <el-alert
              v-if="invokeError"
              type="error"
              :title="invokeError"
              :closable="false"
              show-icon
            />

            <div v-if="invokeResult" class="a2a-invoke-result">
              <div class="a2a-invoke-status-row">
                <span
                  class="a2a-invoke-pill"
                  :class="invokeSucceeded ? 'is-ok' : 'is-fail'"
                >
                  {{ invokeSucceeded ? '调用成功' : '调用失败' }}
                </span>
                <span v-if="invokeResult.state" class="a2a-invoke-chip">
                  状态：{{ invokeResult.state }}
                </span>
                <span class="a2a-invoke-chip">耗时：{{ invokeResult.latency_ms }} ms</span>
              </div>
              <p class="a2a-invoke-message" :class="{ 'is-error': !invokeSucceeded }">
                {{ invokeResult.message }}
              </p>

              <template v-if="invokeResult.ok">
                <div class="a2a-invoke-reply-block">
                  <span class="a2a-detail-label">Agent 回复</span>
                  <div v-if="invokeResult.reply" class="a2a-invoke-reply">
                    {{ invokeResult.reply }}
                  </div>
                  <p v-else class="a2a-detail-empty">
                    Agent 已返回结果，但没有可提取的文本回复。
                  </p>
                </div>

                <div class="a2a-result-block">
                  <div class="a2a-detail-json-head a2a-card-block__head">
                    <div>
                      <strong>{{ resultViewMode === 'pretty' ? '结果详情' : '结果 JSON' }}</strong>
                      <span>
                        {{
                          resultViewMode === 'pretty'
                            ? '以结构化卡片展示 Agent 返回的 task / message'
                            : 'Agent 返回的 A2A task / message 原始对象'
                        }}
                      </span>
                    </div>
                    <div class="a2a-card-block__tools">
                      <div
                        class="a2a-view-switch"
                        role="group"
                        aria-label="调用结果展示模式"
                      >
                        <button
                          type="button"
                          class="a2a-view-switch__btn"
                          :class="{ 'is-active': resultViewMode === 'pretty' }"
                          :aria-pressed="resultViewMode === 'pretty'"
                          @click="resultViewMode = 'pretty'"
                        >
                          美观视图
                        </button>
                        <button
                          type="button"
                          class="a2a-view-switch__btn"
                          :class="{ 'is-active': resultViewMode === 'json' }"
                          :aria-pressed="resultViewMode === 'json'"
                          @click="resultViewMode = 'json'"
                        >
                          JSON
                        </button>
                      </div>
                      <el-button
                        v-if="resultViewMode === 'json'"
                        size="small"
                        :icon="CopyDocument"
                        @click="handleCopyResult"
                      >
                        {{ resultCopied ? '已复制' : '复制 JSON' }}
                      </el-button>
                    </div>
                  </div>

                  <div v-if="resultViewMode === 'pretty'" class="a2a-result-pretty">
                    <template v-if="invokeResultView && invokeResultHasPrettyDetails">
                      <div
                        v-if="
                          invokeResultView.taskId ||
                            invokeResultView.sessionId ||
                            invokeResultView.contextId ||
                            invokeResultView.state ||
                            invokeResultView.timestamp
                        "
                        class="a2a-result-facts"
                      >
                        <div v-if="invokeResultView.taskId" class="a2a-result-fact">
                          <span>任务 ID</span>
                          <code>{{ invokeResultView.taskId }}</code>
                        </div>
                        <div v-if="invokeResultView.state" class="a2a-result-fact">
                          <span>任务状态</span>
                          <strong class="is-state">{{ invokeResultView.state }}</strong>
                        </div>
                        <div v-if="invokeResultView.sessionId" class="a2a-result-fact">
                          <span>会话 ID</span>
                          <code>{{ invokeResultView.sessionId }}</code>
                        </div>
                        <div v-if="invokeResultView.contextId" class="a2a-result-fact">
                          <span>上下文 ID</span>
                          <code>{{ invokeResultView.contextId }}</code>
                        </div>
                        <div v-if="invokeResultView.timestamp" class="a2a-result-fact">
                          <span>时间</span>
                          <strong>{{ invokeResultView.timestamp }}</strong>
                        </div>
                      </div>

                      <div v-if="invokeResultView.statusMessage" class="a2a-result-section">
                        <div class="a2a-result-section__title">
                          <strong>状态消息</strong>
                        </div>
                        <p class="a2a-result-status-message">
                          {{ invokeResultView.statusMessage }}
                        </p>
                      </div>

                      <div
                        v-if="invokeResultView.artifacts.length > 0"
                        class="a2a-result-section"
                      >
                        <div class="a2a-result-section__title">
                          <strong>产物</strong>
                          <span>{{ invokeResultView.artifacts.length }} 个</span>
                        </div>
                        <div class="a2a-result-artifacts">
                          <div
                            v-for="artifact in invokeResultView.artifacts"
                            :key="artifact.key"
                            class="a2a-result-artifact"
                          >
                            <div class="a2a-result-artifact__head">
                              <strong>{{ artifact.name }}</strong>
                              <span v-if="artifact.description">
                                {{ artifact.description }}
                              </span>
                            </div>
                            <div
                              v-for="part in artifact.parts"
                              :key="part.key"
                              class="a2a-result-part"
                            >
                              <span v-if="part.type" class="a2a-result-part__type">
                                {{ part.type }}
                              </span>
                              <pre class="a2a-result-part__text">{{ part.text }}</pre>
                            </div>
                            <p
                              v-if="artifact.parts.length === 0"
                              class="a2a-detail-empty"
                            >
                              该产物没有可展示的内容分段。
                            </p>
                          </div>
                        </div>
                      </div>

                      <div v-if="invokeResultView.message" class="a2a-result-section">
                        <div class="a2a-result-section__title">
                          <strong>消息</strong>
                          <span>{{ invokeResultView.message.role }}</span>
                        </div>
                        <div class="a2a-result-message">
                          <div
                            v-for="part in invokeResultView.message.parts"
                            :key="part.key"
                            class="a2a-result-part"
                          >
                            <span v-if="part.type" class="a2a-result-part__type">
                              {{ part.type }}
                            </span>
                            <pre class="a2a-result-part__text">{{ part.text }}</pre>
                          </div>
                          <p
                            v-if="invokeResultView.message.parts.length === 0"
                            class="a2a-detail-empty"
                          >
                            消息没有文本内容。
                          </p>
                        </div>
                      </div>

                      <div
                        v-if="invokeResultView.metadata.length > 0"
                        class="a2a-result-section"
                      >
                        <div class="a2a-result-section__title">
                          <strong>元数据</strong>
                        </div>
                        <div class="a2a-result-meta">
                          <span
                            v-for="entry in invokeResultView.metadata"
                            :key="entry.key"
                          >
                            <em>{{ entry.key }}</em>
                            {{ entry.value }}
                          </span>
                        </div>
                      </div>
                    </template>
                    <p v-else class="a2a-detail-empty">
                      Agent 返回结果中没有可结构化的字段，可切换到 JSON 查看原始内容。
                    </p>
                  </div>

                  <pre v-else class="a2a-detail-json">{{ invokeResultJson }}</pre>
                </div>
              </template>
            </div>
          </div>
        </el-tab-pane>
      </el-tabs>
    </div>

    <template #footer>
      <el-button type="primary" @click="visible = false">关闭</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.a2a-detail-dialog {
  --el-dialog-padding-primary: 22px;
}

.a2a-detail-dialog :deep(.el-dialog__body) {
  max-height: min(68vh, 680px);
  overflow-y: auto;
  padding-right: 6px;
  margin-right: -6px;
}

.a2a-detail-heading {
  display: flex;
  align-items: center;
  gap: 12px;
  padding-right: 26px;
}

.a2a-detail-heading__icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 42px;
  height: 42px;
  border-radius: 12px;
  color: #4338ca;
  background: linear-gradient(135deg, #eef2ff, #e0e7ff);
  flex-shrink: 0;
}

.a2a-detail-heading__text {
  min-width: 0;
}

.a2a-detail-heading h3 {
  margin: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 17px;
  font-weight: 650;
  color: #0f172a;
}

.a2a-detail-heading p {
  margin: 3px 0 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12.5px;
  color: #64748b;
}

.a2a-status-tag {
  flex-shrink: 0;
  margin-left: auto;
  padding: 3px 9px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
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

.a2a-detail-body {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.a2a-detail-tabs :deep(.el-tabs__header) {
  margin-bottom: 14px;
}

.a2a-tab-panel {
  display: flex;
  flex-direction: column;
  gap: 15px;
}

.a2a-detail-endpoint {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 10px 12px;
  border: 1px solid #e0e7ff;
  border-radius: 10px;
  background: #f8faff;
}

.a2a-detail-endpoint code {
  overflow-wrap: anywhere;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 12px;
  color: #3730a3;
}

.a2a-detail-label {
  font-size: 11px;
  font-weight: 600;
  color: #94a3b8;
}

.a2a-detail-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 9px;
}

.a2a-detail-cell {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 10px 11px;
  border: 1px solid #eef2f7;
  border-radius: 10px;
  background: #f8fafc;
  min-width: 0;
}

.a2a-detail-cell strong {
  font-size: 12.5px;
  font-weight: 600;
  color: #1e293b;
  overflow-wrap: anywhere;
}

.a2a-detail-cell strong.is-time,
.a2a-detail-cell strong.is-modes {
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.a2a-detail-cell small {
  font-size: 10.5px;
  color: #94a3b8;
}

.a2a-detail-cell strong.is-online-text {
  color: #047857;
}

.a2a-detail-cell strong.is-offline-text {
  color: #b45309;
}

.a2a-detail-section {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.a2a-detail-section__head,
.a2a-detail-json-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.a2a-detail-section__head strong,
.a2a-detail-json-head strong {
  font-size: 12.5px;
  font-weight: 650;
  color: #0f172a;
}

.a2a-detail-section__head span,
.a2a-detail-json-head span {
  font-size: 11.5px;
  color: #94a3b8;
}

.a2a-detail-json-head > div:first-child {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.a2a-card-block {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.a2a-card-block__head {
  align-items: flex-start;
  flex-wrap: wrap;
}

.a2a-card-block__tools {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  flex-shrink: 0;
}

.a2a-view-switch {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border: 1px solid #e2e8f0;
  border-radius: 8px;
  background: #f1f5f9;
}

.a2a-view-switch__btn {
  padding: 3px 10px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #64748b;
  font-family: inherit;
  font-size: 11.5px;
  font-weight: 600;
  line-height: 1.5;
  cursor: pointer;
  transition:
    background-color 0.15s ease,
    color 0.15s ease,
    box-shadow 0.15s ease;
}

.a2a-view-switch__btn:hover:not(.is-active) {
  color: #334155;
}

.a2a-view-switch__btn.is-active {
  background: #ffffff;
  color: #4338ca;
  box-shadow: 0 1px 2px rgba(15, 23, 42, 0.08);
}

.a2a-view-switch__btn:focus-visible {
  outline: 2px solid #a5b4fc;
  outline-offset: 1px;
}

.a2a-card-preview {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 16px;
  border: 1px solid #e0e7ff;
  border-radius: 14px;
  background:
    radial-gradient(circle at 100% 0%, rgba(99, 102, 241, 0.1), transparent 42%),
    linear-gradient(180deg, #fafbff 0%, #ffffff 100%);
}

.a2a-card-preview__hero {
  display: flex;
  align-items: flex-start;
  gap: 13px;
  min-width: 0;
}

.a2a-card-preview__avatar {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 48px;
  height: 48px;
  border-radius: 14px;
  color: #ffffff;
  background: linear-gradient(135deg, #6366f1, #8b5cf6);
  box-shadow: 0 6px 16px rgba(99, 102, 241, 0.28);
  flex-shrink: 0;
}

.a2a-card-preview__identity {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
  flex: 1;
}

.a2a-card-preview__title-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.a2a-card-preview__title-row h4 {
  margin: 0 4px 0 0;
  font-size: 16px;
  font-weight: 700;
  color: #0f172a;
  line-height: 1.35;
  overflow-wrap: anywhere;
}

.a2a-card-preview__chip {
  padding: 1px 8px;
  border-radius: 999px;
  background: #eef2ff;
  color: #4338ca;
  font-size: 10.5px;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.a2a-card-preview__chip.is-protocol {
  background: #ecfdf5;
  color: #047857;
}

.a2a-card-preview__identity > p {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.6;
  color: #64748b;
  overflow-wrap: anywhere;
}

.a2a-card-preview__endpoint {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  color: #6366f1;
}

.a2a-card-preview__endpoint code {
  overflow-wrap: anywhere;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  color: #4338ca;
}

.a2a-card-preview__facts {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 8px;
}

.a2a-card-preview__fact {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 9px 11px;
  border: 1px solid #eef2f7;
  border-radius: 10px;
  background: #ffffff;
  min-width: 0;
}

.a2a-card-preview__fact span {
  font-size: 10.5px;
  font-weight: 600;
  color: #94a3b8;
}

.a2a-card-preview__fact strong {
  overflow-wrap: anywhere;
  font-size: 12.5px;
  font-weight: 650;
  color: #1e293b;
}

.a2a-card-preview__fact strong.is-online-text {
  color: #047857;
}

.a2a-card-preview__fact strong.is-offline-text {
  color: #b45309;
}

.a2a-card-preview__section {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.a2a-card-preview__section-title {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
}

.a2a-card-preview__section-title strong {
  font-size: 12.5px;
  font-weight: 650;
  color: #0f172a;
}

.a2a-card-preview__section-title span {
  font-size: 11px;
  color: #94a3b8;
}

.a2a-card-preview__muted {
  font-size: 11.5px;
  color: #94a3b8;
}

.a2a-capability-list {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.a2a-capability-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 9px;
  border: 1px solid #e2e8f0;
  border-radius: 999px;
  background: #ffffff;
  color: #475569;
  font-size: 11.5px;
  font-weight: 600;
  line-height: 1.4;
}

.a2a-capability-chip em {
  font-style: normal;
  font-size: 10.5px;
  font-weight: 500;
  color: #94a3b8;
}

.a2a-capability-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #cbd5e1;
  flex-shrink: 0;
}

.a2a-capability-chip.is-on {
  border-color: #bbf7d0;
  background: #f0fdf4;
  color: #166534;
}

.a2a-capability-chip.is-on .a2a-capability-dot {
  background: #22c55e;
  box-shadow: 0 0 0 2px rgba(34, 197, 94, 0.16);
}

.a2a-capability-chip.is-on em {
  color: #15803d;
}

.a2a-card-preview__grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.a2a-card-preview__cell {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 10px 11px;
  border: 1px solid #eef2f7;
  border-radius: 10px;
  background: #ffffff;
  min-width: 0;
}

.a2a-card-preview__cell strong {
  overflow-wrap: anywhere;
  font-size: 12px;
  font-weight: 600;
  color: #1e293b;
}

.a2a-mode-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}

.a2a-mode-chips code {
  padding: 2px 7px;
  border-radius: 5px;
  background: #eef2ff;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 10.5px;
  font-weight: 600;
}

.a2a-card-preview__link {
  overflow-wrap: anywhere;
  font-size: 11.5px;
  line-height: 1.5;
  color: #4f46e5;
  text-decoration: none;
}

.a2a-card-preview__link:hover {
  text-decoration: underline;
}

.a2a-card-skill-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.a2a-card-skill {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 10px 11px;
  border: 1px solid #eef2f7;
  border-radius: 10px;
  background: #ffffff;
  min-width: 0;
}

.a2a-card-skill__head {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 6px;
}

.a2a-card-skill__head strong {
  font-size: 12.5px;
  font-weight: 650;
  color: #0f766e;
}

.a2a-card-skill__head span {
  overflow-wrap: anywhere;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 10px;
  color: #94a3b8;
}

.a2a-card-skill p {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.55;
  color: #64748b;
}

.a2a-result-block {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.a2a-result-pretty {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.a2a-result-facts {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.a2a-result-fact {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 9px 11px;
  border: 1px solid #eef2f7;
  border-radius: 10px;
  background: #f8fafc;
  min-width: 0;
}

.a2a-result-fact span {
  font-size: 10.5px;
  font-weight: 600;
  color: #94a3b8;
}

.a2a-result-fact code,
.a2a-result-fact strong {
  overflow-wrap: anywhere;
  font-size: 11.5px;
  font-weight: 600;
  color: #334155;
}

.a2a-result-fact code {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11px;
}

.a2a-result-fact strong.is-state {
  color: #047857;
}

.a2a-result-section {
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.a2a-result-section__title {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
}

.a2a-result-section__title strong {
  font-size: 12.5px;
  font-weight: 650;
  color: #0f172a;
}

.a2a-result-section__title span {
  font-size: 11px;
  color: #94a3b8;
}

.a2a-result-status-message {
  margin: 0;
  padding: 10px 12px;
  border: 1px solid #e0e7ff;
  border-radius: 10px;
  background: #f8faff;
  font-size: 12px;
  line-height: 1.65;
  color: #475569;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.a2a-result-artifacts,
.a2a-result-message {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.a2a-result-artifact {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 11px 12px;
  border: 1px solid #dbeafe;
  border-radius: 11px;
  background: #f8fbff;
}

.a2a-result-artifact__head {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 6px 10px;
}

.a2a-result-artifact__head strong {
  font-size: 12.5px;
  font-weight: 650;
  color: #1d4ed8;
}

.a2a-result-artifact__head span {
  font-size: 11.5px;
  color: #64748b;
}

.a2a-result-part {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.a2a-result-part__type {
  align-self: flex-start;
  padding: 1px 7px;
  border-radius: 5px;
  background: #e0e7ff;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 10px;
  font-weight: 600;
}

.a2a-result-part__text {
  margin: 0;
  padding: 10px 12px;
  max-height: 220px;
  overflow: auto;
  border: 1px solid #e2e8f0;
  border-radius: 9px;
  background: #ffffff;
  color: #0f172a;
  font-family: inherit;
  font-size: 12.5px;
  line-height: 1.65;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.a2a-result-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.a2a-result-meta span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 8px;
  border-radius: 6px;
  background: #f1f5f9;
  color: #475569;
  font-size: 11px;
  overflow-wrap: anywhere;
}

.a2a-result-meta em {
  font-style: normal;
  font-weight: 650;
  color: #334155;
}

.a2a-skill-list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 9px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.a2a-skill-list > li {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 10px 11px;
  border: 1px solid #eef2f7;
  border-radius: 10px;
  background: #f8fafc;
  min-width: 0;
}

.a2a-skill-head {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 6px;
}

.a2a-skill-head strong {
  font-size: 12.5px;
  font-weight: 650;
  color: #0f766e;
}

.a2a-skill-id {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 10px;
  color: #94a3b8;
  overflow-wrap: anywhere;
}

.a2a-skill-list p {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.55;
  color: #64748b;
}

.a2a-skill-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.a2a-skill-tags span {
  padding: 1px 6px;
  border-radius: 4px;
  background: #e0f2fe;
  color: #0369a1;
  font-size: 10px;
  font-weight: 600;
}

.a2a-skill-modes {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  font-size: 10.5px;
  color: #64748b;
}

.a2a-skill-examples {
  margin: 0;
  padding-left: 16px;
  font-size: 10.5px;
  line-height: 1.55;
  color: #94a3b8;
}

.a2a-detail-empty {
  margin: 0;
  padding: 12px;
  border: 1px dashed #e2e8f0;
  border-radius: 10px;
  font-size: 12px;
  color: #94a3b8;
}

.a2a-detail-json {
  max-height: 280px;
  margin: 0;
  padding: 12px 14px;
  overflow: auto;
  border-radius: 10px;
  background: #0f172a;
  color: #e2e8f0;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11px;
  line-height: 1.65;
  white-space: pre;
}

.a2a-detail-json-head code {
  padding: 1px 4px;
  border-radius: 4px;
  background: #f1f5f9;
  color: #4338ca;
  font-size: 0.92em;
}

.a2a-invoke-intro {
  margin: 0;
  padding: 10px 12px;
  border: 1px solid #e0e7ff;
  border-radius: 10px;
  background: #f8faff;
  font-size: 12px;
  line-height: 1.65;
  color: #475569;
}

.a2a-invoke-intro code {
  padding: 1px 4px;
  border-radius: 4px;
  background: #eef2ff;
  color: #4338ca;
  font-size: 0.92em;
}

.a2a-invoke-section {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.a2a-invoke-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
}

.a2a-invoke-head strong {
  font-size: 12.5px;
  font-weight: 650;
  color: #0f172a;
}

.a2a-invoke-head span {
  font-size: 11.5px;
  color: #94a3b8;
}

.a2a-invoke-examples {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.a2a-invoke-examples__label {
  font-size: 11.5px;
  color: #94a3b8;
}

.a2a-example-chip {
  max-width: 100%;
  padding: 3px 9px;
  border: 1px solid #c7d2fe;
  border-radius: 999px;
  background: #eef2ff;
  color: #4338ca;
  font-size: 11.5px;
  font-family: inherit;
  cursor: pointer;
  overflow-wrap: anywhere;
  transition:
    background-color 0.15s ease,
    border-color 0.15s ease;
}

.a2a-example-chip:hover:not(:disabled) {
  border-color: #a5b4fc;
  background: #e0e7ff;
}

.a2a-example-chip:disabled {
  cursor: not-allowed;
  opacity: 0.6;
}

.a2a-invoke-controls {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
}

.a2a-invoke-timeout {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: #64748b;
}

.a2a-invoke-timeout :deep(.el-input-number) {
  width: 112px;
}

.a2a-invoke-result {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px 14px;
  border: 1px solid #e2e8f0;
  border-radius: 12px;
  background: #ffffff;
}

.a2a-invoke-status-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.a2a-invoke-pill {
  padding: 2px 9px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 650;
}

.a2a-invoke-pill.is-ok {
  background: #ecfdf5;
  color: #047857;
}

.a2a-invoke-pill.is-fail {
  background: #fef2f2;
  color: #b91c1c;
}

.a2a-invoke-chip {
  padding: 2px 8px;
  border-radius: 999px;
  background: #f1f5f9;
  color: #475569;
  font-size: 11px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.a2a-invoke-message {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.6;
  color: #475569;
}

.a2a-invoke-message.is-error {
  color: #b91c1c;
}

.a2a-invoke-reply-block {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.a2a-invoke-reply {
  max-height: 240px;
  padding: 12px 14px;
  overflow: auto;
  border: 1px solid #e2e8f0;
  border-radius: 10px;
  background: #f8fafc;
  color: #0f172a;
  font-size: 13px;
  line-height: 1.65;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

@media (max-width: 720px) {
  .a2a-detail-grid,
  .a2a-card-preview__facts {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .a2a-skill-list,
  .a2a-card-skill-grid,
  .a2a-card-preview__grid,
  .a2a-result-facts {
    grid-template-columns: minmax(0, 1fr);
  }

  .a2a-invoke-head {
    flex-direction: column;
    gap: 2px;
  }

  .a2a-invoke-controls {
    align-items: stretch;
  }
}
</style>
