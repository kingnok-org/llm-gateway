<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import {
  CircleCheck,
  Connection,
  CopyDocument,
  Cpu,
  Link,
  Lock,
  Refresh,
  Search,
  VideoPlay,
  WarningFilled,
} from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type {
  CallMcpToolRequest,
  McpServerResponse,
  McpTool,
  McpToolCallResponse,
} from '@/api/types'
import { useMcpStore } from '@/stores/mcp'
import { formatDateTime } from '@/utils/format'

type FieldKind = 'string' | 'enum' | 'number' | 'integer' | 'boolean' | 'json'
type FieldValue = string | number | boolean | null

interface SchemaField {
  name: string
  title: string
  description: string
  kind: FieldKind
  required: boolean
  enumOptions: string[]
  schema: Record<string, unknown>
}

interface BuildResult {
  value: Record<string, unknown>
  valid: boolean
  errors: Record<string, string>
}

interface ToolFlags {
  readOnly: boolean
  destructive: boolean
}

const props = defineProps<{
  modelValue: boolean
  server: McpServerResponse | null
  initialToolName?: string | null
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
}>()

const store = useMcpStore()

const visible = computed({
  get: () => props.modelValue,
  set: (value: boolean) => emit('update:modelValue', value),
})

const toolQuery = ref('')
const selectedToolName = ref('')
const fieldValues = ref<Record<string, FieldValue>>({})
const rawArguments = ref('{}')
const showErrors = ref(false)
const testing = ref(false)
const refreshing = ref(false)
const testResult = ref<McpToolCallResponse | null>(null)
const testError = ref<string | null>(null)
let testSequence = 0

const tools = computed<McpTool[]>(() => props.server?.tools ?? [])
const selectedTool = computed<McpTool | null>(
  () => tools.value.find((tool) => tool.name === selectedToolName.value) ?? null,
)
const fields = computed<SchemaField[]>(() => parseSchemaFields(selectedTool.value?.input_schema))
const rawMode = computed(() => fields.value.length === 0)
const requiredCount = computed(() => fields.value.filter((field) => field.required).length)
const schemaSignature = computed(() => {
  try {
    return JSON.stringify(selectedTool.value?.input_schema ?? {})
  } catch {
    return ''
  }
})

const filteredTools = computed<McpTool[]>(() => {
  const keyword = toolQuery.value.trim().toLowerCase()
  if (!keyword) {
    return tools.value
  }
  return tools.value.filter((tool) => {
    const haystack = [tool.name, tool.title ?? '', tool.description].join(' ').toLowerCase()
    return haystack.includes(keyword)
  })
})

const tokenLabel = computed(() => {
  const masked = props.server?.auth_token_masked
  if (!masked) {
    return '未设置访问令牌'
  }
  return `已保存 ${masked}，测试调用时自动附带`
})

const buildResult = computed<BuildResult>(() => {
  if (!selectedTool.value) {
    return { value: {}, valid: false, errors: {} }
  }
  if (rawMode.value) {
    const raw = rawArguments.value.trim()
    if (!raw) {
      return { value: {}, valid: false, errors: { _raw: '请输入 JSON 对象，例如 {}' } }
    }
    try {
      const parsed: unknown = JSON.parse(raw)
      if (!isRecord(parsed)) {
        return { value: {}, valid: false, errors: { _raw: '工具参数必须是 JSON 对象' } }
      }
      return { value: parsed, valid: true, errors: {} }
    } catch {
      return {
        value: {},
        valid: false,
        errors: { _raw: 'JSON 格式不正确，请检查引号、逗号与括号' },
      }
    }
  }

  const value: Record<string, unknown> = {}
  const errors: Record<string, string> = {}
  for (const field of fields.value) {
    const current = fieldValues.value[field.name]
    if (field.kind === 'string' || field.kind === 'enum') {
      const text = typeof current === 'string' ? current : ''
      if (!text.trim()) {
        if (field.required) {
          errors[field.name] = `请填写必填参数 ${field.name}`
        }
        continue
      }
      value[field.name] = text
    } else if (field.kind === 'number' || field.kind === 'integer') {
      if (typeof current !== 'number' || !Number.isFinite(current)) {
        if (field.required) {
          errors[field.name] = `请填写必填参数 ${field.name}`
        }
        continue
      }
      if (field.kind === 'integer' && !Number.isInteger(current)) {
        errors[field.name] = `参数 ${field.name} 必须是整数`
        continue
      }
      value[field.name] = current
    } else if (field.kind === 'boolean') {
      value[field.name] = current === true
    } else {
      const text = typeof current === 'string' ? current.trim() : ''
      if (!text) {
        if (field.required) {
          errors[field.name] = `请填写必填参数 ${field.name}`
        }
        continue
      }
      try {
        value[field.name] = JSON.parse(text)
      } catch {
        errors[field.name] = `参数 ${field.name} 必须是合法 JSON`
      }
    }
  }
  return { value, valid: Object.keys(errors).length === 0, errors }
})

const argumentsJson = computed(() => {
  if (rawMode.value) {
    const raw = rawArguments.value.trim()
    if (!raw) {
      return '{}'
    }
    try {
      return JSON.stringify(JSON.parse(raw), null, 2)
    } catch {
      return raw
    }
  }
  return JSON.stringify(buildResult.value.value, null, 2)
})

const rawError = computed(() => buildResult.value.errors._raw ?? null)

const resultJsonText = computed(() => {
  const result = testResult.value?.result
  if (result === undefined || result === null) {
    return ''
  }
  return prettyJson(result)
})

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function schemaType(value: unknown): string {
  if (typeof value === 'string') {
    return value
  }
  if (Array.isArray(value)) {
    for (const item of value) {
      if (typeof item === 'string' && item !== 'null') {
        return item
      }
    }
  }
  return ''
}

function parseSchemaFields(schema: unknown): SchemaField[] {
  if (!isRecord(schema)) {
    return []
  }
  const properties = schema.properties
  if (!isRecord(properties)) {
    return []
  }
  const requiredRaw = schema.required
  const required = new Set(
    Array.isArray(requiredRaw)
      ? requiredRaw.filter((item): item is string => typeof item === 'string')
      : [],
  )
  const result: SchemaField[] = []
  for (const [name, raw] of Object.entries(properties)) {
    const property = isRecord(raw) ? raw : {}
    const type = schemaType(property.type)
    const enumRaw = property.enum
    const enumOptions = Array.isArray(enumRaw)
      ? enumRaw.filter((item): item is string => typeof item === 'string')
      : []
    let kind: FieldKind = 'json'
    if (enumOptions.length > 0 && (type === '' || type === 'string')) {
      kind = 'enum'
    } else if (type === 'string') {
      kind = 'string'
    } else if (type === 'number') {
      kind = 'number'
    } else if (type === 'integer') {
      kind = 'integer'
    } else if (type === 'boolean') {
      kind = 'boolean'
    }
    const rawTitle = property.title
    const title = typeof rawTitle === 'string' && rawTitle.trim() ? rawTitle.trim() : name
    const rawDescription = property.description
    const description = typeof rawDescription === 'string' ? rawDescription.trim() : ''
    result.push({
      name,
      title,
      description,
      kind,
      required: required.has(name),
      enumOptions,
      schema: property,
    })
  }
  return result
}

function initialValueForField(field: SchemaField): FieldValue {
  const fallback = field.schema.default
  if (field.kind === 'string' || field.kind === 'enum') {
    return typeof fallback === 'string' ? fallback : ''
  }
  if (field.kind === 'number' || field.kind === 'integer') {
    return typeof fallback === 'number' && Number.isFinite(fallback) ? fallback : null
  }
  if (field.kind === 'boolean') {
    return typeof fallback === 'boolean' ? fallback : false
  }
  if (fallback === undefined) {
    return ''
  }
  try {
    const serialized = JSON.stringify(fallback, null, 2)
    return typeof serialized === 'string' ? serialized : ''
  } catch {
    return ''
  }
}

function fieldTypeLabel(field: SchemaField): string {
  if (field.kind === 'enum') {
    return 'enum'
  }
  if (field.kind === 'json') {
    const type = schemaType(field.schema.type)
    return type || 'json'
  }
  return field.kind
}

function fieldMin(field: SchemaField): number | undefined {
  const value = field.schema.minimum
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined
}

function fieldMax(field: SchemaField): number | undefined {
  const value = field.schema.maximum
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined
}

function fieldError(name: string): string | null {
  return buildResult.value.errors[name] ?? null
}

function stringFieldValue(name: string): string {
  const value = fieldValues.value[name]
  return typeof value === 'string' ? value : ''
}

function numberFieldValue(name: string): number | undefined {
  const value = fieldValues.value[name]
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined
}

function booleanFieldValue(name: string): boolean {
  return fieldValues.value[name] === true
}

function setFieldValue(name: string, value: FieldValue): void {
  fieldValues.value = { ...fieldValues.value, [name]: value }
}

function updateStringField(name: string, value: unknown): void {
  setFieldValue(name, typeof value === 'string' ? value : '')
}

function updateNumberField(name: string, value: unknown): void {
  setFieldValue(name, typeof value === 'number' && Number.isFinite(value) ? value : null)
}

function updateBooleanField(name: string, value: unknown): void {
  setFieldValue(name, value === true)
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
  const badges: string[] = []
  if (flags.readOnly) {
    badges.push('只读')
  }
  if (flags.destructive) {
    badges.push('破坏性')
  }
  return badges
}

function prettyJson(value: unknown): string {
  try {
    const text = JSON.stringify(value, null, 2)
    return typeof text === 'string' ? text : String(value)
  } catch {
    return String(value)
  }
}

function initializeForm(): void {
  testSequence += 1
  testing.value = false
  const next: Record<string, FieldValue> = {}
  for (const field of fields.value) {
    next[field.name] = initialValueForField(field)
  }
  fieldValues.value = next
  rawArguments.value = '{}'
  showErrors.value = false
  testResult.value = null
  testError.value = null
}

function syncSelectedTool(): void {
  if (!tools.value.some((tool) => tool.name === selectedToolName.value)) {
    selectedToolName.value = tools.value[0]?.name ?? ''
  }
}

function selectTool(name: string): void {
  if (name === selectedToolName.value) {
    return
  }
  selectedToolName.value = name
}

function resetForm(): void {
  initializeForm()
}

async function handleTestTool(): Promise<void> {
  const server = props.server
  const tool = selectedTool.value
  if (!server || !tool || testing.value) {
    return
  }
  showErrors.value = true
  if (!buildResult.value.valid) {
    ElMessage.warning('请先修正参数表单中的错误')
    return
  }

  const sequence = ++testSequence
  testing.value = true
  testResult.value = null
  testError.value = null
  const payload: CallMcpToolRequest = {
    name: tool.name,
    arguments: buildResult.value.value,
  }
  try {
    const response = await store.callServerTool(server.id, payload)
    if (sequence !== testSequence) {
      return
    }
    testResult.value = response
  } catch (error: unknown) {
    if (sequence !== testSequence) {
      return
    }
    const message = getErrorMessage(error)
    testError.value = message
    ElMessage.error(message)
  } finally {
    if (sequence === testSequence) {
      testing.value = false
    }
  }
}

async function handleRefreshTools(): Promise<void> {
  const server = props.server
  if (!server || refreshing.value) {
    return
  }
  refreshing.value = true
  try {
    const updated = await store.refreshServerTools(server.id)
    await store.fetchTools()
    ElMessage.success(`已重新发现 ${updated.tools.length} 个 MCP 工具`)
    store.error = null
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    refreshing.value = false
  }
}

async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text)
    ElMessage.success('已复制到剪贴板')
  } catch {
    ElMessage.warning('复制失败，请手动选择文本复制')
  }
}

function preferredToolName(): string {
  const requested = props.initialToolName
  if (requested && tools.value.some((tool) => tool.name === requested)) {
    return requested
  }
  return tools.value[0]?.name ?? ''
}

watch(
  () => props.modelValue,
  (open) => {
    if (!open) {
      testSequence += 1
      testing.value = false
      return
    }
    toolQuery.value = ''
    selectedToolName.value = preferredToolName()
    initializeForm()
  },
  { immediate: true },
)

watch(
  () =>
    [props.server?.id ?? '', tools.value.map((tool) => tool.name).join('\u0000')] as const,
  () => {
    if (!props.modelValue) {
      return
    }
    syncSelectedTool()
  },
)

watch(
  () => [
    props.server?.id ?? '',
    selectedTool.value?.name ?? '',
    schemaSignature.value,
  ] as const,
  () => {
    if (!props.modelValue) {
      return
    }
    initializeForm()
  },
)
</script>

<template>
  <el-dialog
    v-model="visible"
    width="min(1100px, 95vw)"
    align-center
    append-to-body
    :close-on-press-escape="!testing"
    class="mcp-detail-dialog"
  >
    <template #header>
      <div class="detail-heading">
        <span class="detail-heading__icon">
          <el-icon :size="20"><Connection /></el-icon>
        </span>
        <div class="detail-heading__text">
          <div class="detail-title-line">
            <h3>{{ server?.name ?? 'MCP 服务详情' }}</h3>
            <span
              v-if="server"
              class="status-pill"
              :class="{ 'is-off': !server.enabled }"
            >
              {{ server.enabled ? '已启用' : '已停用' }}
            </span>
          </div>
          <p>{{ server?.description || '该 MCP 服务暂无描述' }}</p>
        </div>
      </div>
    </template>

    <div v-if="server" class="detail-body">
      <div class="detail-meta">
        <span class="meta-item" :title="server.url">
          <el-icon :size="13"><Link /></el-icon>
          <code>{{ server.url }}</code>
        </span>
        <span class="meta-item">
          <el-icon :size="13"><Lock /></el-icon>
          <span>{{ tokenLabel }}</span>
        </span>
        <span class="meta-item">
          <el-icon :size="13"><Cpu /></el-icon>
          <span>
            {{
              server.tools_refreshed_at
                ? `发现于 ${formatDateTime(server.tools_refreshed_at)}`
                : '尚未成功发现工具'
            }}
          </span>
        </span>
      </div>

      <div class="detail-grid">
        <aside class="tool-pane">
          <div class="pane-head">
            <div class="pane-title">
              <strong>MCP 工具</strong>
              <span>{{ filteredTools.length }} / {{ tools.length }}</span>
            </div>
            <el-button
              size="small"
              text
              type="primary"
              :icon="Refresh"
              :loading="refreshing"
              @click="handleRefreshTools"
            >
              刷新
            </el-button>
          </div>

          <el-input
            v-model="toolQuery"
            size="small"
            class="tool-search"
            placeholder="搜索工具名或描述"
            clearable
            :prefix-icon="Search"
          />

          <div v-if="tools.length === 0" class="pane-empty">
            <span class="pane-empty__icon">
              <el-icon :size="22"><Cpu /></el-icon>
            </span>
            <strong>尚未发现任何工具</strong>
            <p>该 MCP 服务当前没有缓存的工具，可点击上方「刷新」重新握手并调用 tools/list。</p>
          </div>

          <div v-else-if="filteredTools.length === 0" class="pane-empty is-compact">
            <span class="pane-empty__icon">
              <el-icon :size="20"><Search /></el-icon>
            </span>
            <strong>没有匹配的工具</strong>
            <p>请调整或清空搜索关键词。</p>
          </div>

          <ul v-else class="tool-list">
            <li v-for="tool in filteredTools" :key="tool.name">
              <button
                type="button"
                class="tool-item"
                :class="{ 'is-active': tool.name === selectedToolName }"
                @click="selectTool(tool.name)"
              >
                <span class="tool-item__top">
                  <code>{{ tool.name }}</code>
                  <em
                    v-for="badge in annotationBadges(tool.annotations)"
                    :key="badge"
                    class="annotation-badge"
                    :class="{ 'is-warning': badge === '破坏性' }"
                  >
                    {{ badge }}
                  </em>
                </span>
                <span v-if="tool.title" class="tool-item__title">{{ tool.title }}</span>
                <span class="tool-item__desc">{{ tool.description || '暂无描述' }}</span>
              </button>
            </li>
          </ul>
        </aside>

        <section v-if="selectedTool" class="tool-detail">
          <div class="tool-head">
            <div class="tool-head__main">
              <div class="tool-head__title">
                <code>{{ selectedTool.name }}</code>
                <span class="exposed-name">{{ server.name }}__{{ selectedTool.name }}</span>
                <em
                  v-for="badge in annotationBadges(selectedTool.annotations)"
                  :key="badge"
                  class="annotation-badge"
                  :class="{ 'is-warning': badge === '破坏性' }"
                >
                  {{ badge }}
                </em>
              </div>
              <p class="tool-head__desc">{{ selectedTool.description || '该工具暂无描述' }}</p>
              <p v-if="selectedTool.title" class="tool-head__subtitle">
                标题：{{ selectedTool.title }}
              </p>
            </div>
          </div>

          <div class="detail-scroll">
            <div class="tool-section">
              <div class="section-head">
                <div class="section-title">
                  <strong>参数表单</strong>
                  <span v-if="!rawMode">
                    共 {{ fields.length }} 个参数
                    <template v-if="requiredCount > 0"> · {{ requiredCount }} 个必填</template>
                  </span>
                  <span v-else>按工具的 inputSchema 直接编辑 JSON 参数对象</span>
                </div>
                <el-button size="small" text @click="resetForm">重置参数</el-button>
              </div>

              <template v-if="rawMode">
                <el-input
                  v-model="rawArguments"
                  type="textarea"
                  :rows="8"
                  resize="vertical"
                  spellcheck="false"
                  placeholder="请输入 JSON 参数对象，例如 {&quot;query&quot;: &quot;部署说明&quot;}"
                  class="json-editor"
                />
                <p v-if="showErrors && rawError" class="field-error">
                  <el-icon :size="13"><WarningFilled /></el-icon>
                  <span>{{ rawError }}</span>
                </p>
              </template>

              <div v-else class="param-list">
                <div
                  v-for="field in fields"
                  :key="field.name"
                  class="param-field"
                  :class="{ 'has-error': showErrors && fieldError(field.name) }"
                >
                  <div class="param-label">
                    <label :for="`mcp-param-${field.name}`">{{ field.name }}</label>
                    <span v-if="field.required" class="required-chip">必填</span>
                    <code class="type-chip">{{ fieldTypeLabel(field) }}</code>
                  </div>
                  <p
                    v-if="field.title !== field.name || field.description"
                    class="param-desc"
                  >
                    <strong v-if="field.title !== field.name">{{ field.title }}</strong>
                    <span v-if="field.description">{{ field.description }}</span>
                  </p>

                  <el-select
                    v-if="field.kind === 'enum'"
                    :id="`mcp-param-${field.name}`"
                    :model-value="stringFieldValue(field.name)"
                    class="field-control"
                    :placeholder="field.required ? '请选择' : '可选'"
                    :clearable="!field.required"
                    @update:model-value="(value) => updateStringField(field.name, value)"
                  >
                    <el-option
                      v-for="option in field.enumOptions"
                      :key="option"
                      :label="option"
                      :value="option"
                    />
                  </el-select>

                  <el-input
                    v-else-if="field.kind === 'string'"
                    :id="`mcp-param-${field.name}`"
                    :model-value="stringFieldValue(field.name)"
                    :placeholder="field.required ? '必填' : '可选'"
                    clearable
                    @update:model-value="(value) => updateStringField(field.name, value)"
                  />

                  <el-input-number
                    v-else-if="field.kind === 'number' || field.kind === 'integer'"
                    :id="`mcp-param-${field.name}`"
                    :model-value="numberFieldValue(field.name)"
                    class="field-control"
                    :min="fieldMin(field)"
                    :max="fieldMax(field)"
                    :step="field.kind === 'integer' ? 1 : 0.1"
                    :placeholder="field.required ? '必填' : '可选'"
                    controls-position="right"
                    @update:model-value="(value) => updateNumberField(field.name, value)"
                  />

                  <div v-else-if="field.kind === 'boolean'" class="switch-field">
                    <el-switch
                      :id="`mcp-param-${field.name}`"
                      :model-value="booleanFieldValue(field.name)"
                      @update:model-value="(value) => updateBooleanField(field.name, value)"
                    />
                    <span>{{ booleanFieldValue(field.name) ? 'true' : 'false' }}</span>
                  </div>

                  <el-input
                    v-else
                    :id="`mcp-param-${field.name}`"
                    :model-value="stringFieldValue(field.name)"
                    type="textarea"
                    :rows="3"
                    resize="vertical"
                    spellcheck="false"
                    placeholder="请输入合法 JSON，例如 {&quot;key&quot;: &quot;value&quot;} 或 [1, 2]"
                    class="json-editor"
                    @update:model-value="(value) => updateStringField(field.name, value)"
                  />

                  <p v-if="showErrors && fieldError(field.name)" class="field-error">
                    <el-icon :size="13"><WarningFilled /></el-icon>
                    <span>{{ fieldError(field.name) }}</span>
                  </p>
                </div>
              </div>
            </div>

            <div class="tool-section">
              <div class="section-head">
                <div class="section-title">
                  <strong>JSON 参数预览</strong>
                  <span>作为 tools/call 的 arguments 发送</span>
                </div>
                <el-button
                  size="small"
                  text
                  type="primary"
                  :icon="CopyDocument"
                  @click="copyText(argumentsJson)"
                >
                  复制
                </el-button>
              </div>
              <pre class="json-panel">{{ argumentsJson }}</pre>
            </div>

            <div class="test-bar">
              <p class="test-note">
                <el-icon :size="14"><Lock /></el-icon>
                <span>测试调用由网关使用已保存的端点与访问令牌自动附带认证，令牌不会返回浏览器。</span>
              </p>
              <el-button
                type="primary"
                :icon="VideoPlay"
                :loading="testing"
                @click="handleTestTool"
              >
                测试工具调用
              </el-button>
            </div>

            <div v-if="testError" class="test-result is-error">
              <div class="test-result__head">
                <el-icon :size="16"><WarningFilled /></el-icon>
                <strong>调用失败</strong>
              </div>
              <p>{{ testError }}</p>
            </div>

            <div
              v-else-if="testResult"
              class="test-result"
              :class="testResult.ok ? 'is-success' : 'is-warning'"
            >
              <div class="test-result__head">
                <el-icon :size="16">
                  <CircleCheck v-if="testResult.ok" />
                  <WarningFilled v-else />
                </el-icon>
                <strong>{{ testResult.ok ? '调用成功' : '调用失败' }}</strong>
                <span class="latency">{{ testResult.latency_ms }} ms</span>
              </div>
              <p>{{ testResult.message }}</p>
              <div v-if="resultJsonText" class="result-json">
                <div class="result-json__bar">
                  <span>返回结果（JSON）</span>
                  <el-button
                    size="small"
                    text
                    type="primary"
                    :icon="CopyDocument"
                    @click="copyText(resultJsonText)"
                  >
                    复制
                  </el-button>
                </div>
                <pre>{{ resultJsonText }}</pre>
              </div>
            </div>
          </div>
        </section>

        <section v-else class="tool-detail tool-detail--empty">
          <span class="pane-empty__icon">
            <el-icon :size="26"><Cpu /></el-icon>
          </span>
          <strong>选择左侧工具查看参数并测试</strong>
          <p>点选一个 MCP 工具后，将按其 inputSchema 生成参数表单与 JSON 内容。</p>
        </section>
      </div>
    </div>

    <div v-else class="detail-missing">MCP 服务不存在或已被删除。</div>

    <template #footer>
      <div class="detail-footer">
        <span class="detail-footer__note">
          测试调用会真实访问上游 MCP 服务的 tools/call，并使用该服务已保存的访问令牌。
        </span>
        <el-button @click="visible = false">关闭</el-button>
      </div>
    </template>
  </el-dialog>
</template>

<style scoped>
.detail-heading {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.detail-heading__icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 42px;
  height: 42px;
  border-radius: 12px;
  color: #0f766e;
  background: linear-gradient(135deg, #ecfeff, #cffafe);
  flex-shrink: 0;
}

.detail-heading__text {
  min-width: 0;
}

.detail-title-line {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.detail-heading h3 {
  margin: 0;
  font-size: 17px;
  font-weight: 650;
  color: #0f172a;
}

.detail-heading p {
  margin: 3px 0 0;
  font-size: 12.5px;
  color: #64748b;
}

.status-pill {
  display: inline-flex;
  align-items: center;
  padding: 1px 7px;
  border: 1px solid #a7f3d0;
  border-radius: 999px;
  background: #ecfdf5;
  color: #047857;
  font-size: 10.5px;
  font-weight: 600;
}

.status-pill.is-off {
  border-color: #e2e8f0;
  background: #f1f5f9;
  color: #64748b;
}

.detail-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
}

.detail-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 16px;
  padding: 9px 12px;
  border: 1px solid #eef2f7;
  border-radius: 10px;
  background: #f8fafc;
  font-size: 11.5px;
  color: #64748b;
}

.meta-item {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  max-width: 100%;
  line-height: 1.5;
}

.meta-item .el-icon {
  flex-shrink: 0;
  color: #94a3b8;
}

.meta-item code {
  max-width: 380px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11px;
  color: #334155;
}

.detail-grid {
  display: grid;
  grid-template-columns: 270px minmax(0, 1fr);
  gap: 14px;
  height: min(620px, 66vh);
  min-height: 400px;
}

.tool-pane {
  display: flex;
  flex-direction: column;
  gap: 9px;
  min-width: 0;
  min-height: 0;
  padding: 11px;
  border: 1px solid #e8edf4;
  border-radius: 12px;
  background: #f8fafc;
}

.pane-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.pane-title {
  display: flex;
  align-items: baseline;
  gap: 6px;
  min-width: 0;
}

.pane-title strong {
  font-size: 13px;
  font-weight: 650;
  color: #0f172a;
}

.pane-title span {
  font-size: 11px;
  color: #94a3b8;
  font-variant-numeric: tabular-nums;
}

.tool-search :deep(.el-input__wrapper) {
  border-radius: 8px;
}

.tool-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-height: 0;
  margin: 0;
  padding: 0 2px 0 0;
  overflow-y: auto;
  list-style: none;
}

.tool-item {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 3px;
  width: 100%;
  padding: 9px 10px;
  border: 1px solid #e8edf4;
  border-radius: 9px;
  background: #fff;
  text-align: left;
  cursor: pointer;
  transition:
    border-color 0.16s ease,
    box-shadow 0.16s ease,
    background 0.16s ease;
}

.tool-item:hover {
  border-color: #c7d2fe;
  background: #f5f7ff;
}

.tool-item.is-active {
  border-color: #818cf8;
  background: #eef2ff;
  box-shadow: 0 0 0 2px rgba(129, 140, 248, 0.15);
}

.tool-item__top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  width: 100%;
}

.tool-item__top code {
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  font-weight: 600;
  color: #3730a3;
}

.tool-item__title {
  font-size: 11px;
  color: #475569;
}

.tool-item__desc {
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  font-size: 11px;
  line-height: 1.5;
  color: #64748b;
}

.annotation-badge {
  padding: 1px 5px;
  border-radius: 4px;
  background: #e0f2fe;
  color: #0369a1;
  font-size: 9.5px;
  font-style: normal;
  font-weight: 600;
  white-space: nowrap;
}

.annotation-badge.is-warning {
  background: #fef3c7;
  color: #b45309;
}

.pane-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 100%;
  min-height: 180px;
  padding: 18px 14px;
  text-align: center;
}

.pane-empty.is-compact {
  min-height: 140px;
}

.pane-empty__icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 44px;
  height: 44px;
  border-radius: 12px;
  background: #eef2ff;
  color: #6366f1;
}

.pane-empty strong {
  font-size: 12.5px;
  color: #334155;
}

.pane-empty p {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: #94a3b8;
}

.tool-detail {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  border: 1px solid #e8edf4;
  border-radius: 12px;
  background: #fff;
}

.tool-detail--empty {
  align-items: center;
  justify-content: center;
  gap: 7px;
  text-align: center;
  color: #64748b;
}

.tool-detail--empty strong {
  font-size: 13px;
  color: #334155;
}

.tool-detail--empty p {
  margin: 0;
  max-width: 320px;
  font-size: 12px;
  line-height: 1.6;
}

.tool-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 15px 10px;
  border-bottom: 1px solid #eef2f7;
}

.tool-head__main {
  min-width: 0;
}

.tool-head__title {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.tool-head__title code {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 13px;
  font-weight: 650;
  color: #1e1b4b;
}

.exposed-name {
  padding: 2px 7px;
  border: 1px solid #e0e7ff;
  border-radius: 6px;
  background: #eef2ff;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 10.5px;
}

.tool-head__desc {
  margin: 5px 0 0;
  font-size: 12px;
  line-height: 1.6;
  color: #64748b;
}

.tool-head__subtitle {
  margin: 3px 0 0;
  font-size: 11px;
  color: #94a3b8;
}

.detail-scroll {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-height: 0;
  padding: 13px 15px 15px;
  overflow-y: auto;
}

.tool-section {
  display: flex;
  flex-direction: column;
  gap: 9px;
}

.section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.section-title {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 7px;
  min-width: 0;
}

.section-title strong {
  font-size: 12.5px;
  font-weight: 650;
  color: #0f172a;
}

.section-title span {
  font-size: 11px;
  color: #94a3b8;
}

.param-list {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.param-field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 10px 11px;
  border: 1px solid #eef2f7;
  border-radius: 9px;
  background: #fbfcfe;
}

.param-field.has-error {
  border-color: #fecaca;
  background: #fef2f2;
}

.param-label {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
}

.param-label label {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 12px;
  font-weight: 650;
  color: #1e293b;
}

.required-chip {
  padding: 1px 5px;
  border-radius: 4px;
  background: #fee2e2;
  color: #b91c1c;
  font-size: 9.5px;
  font-weight: 600;
}

.type-chip {
  padding: 1px 5px;
  border-radius: 4px;
  background: #e0f2fe;
  color: #0369a1;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 9.5px;
  font-weight: 600;
}

.param-desc {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 6px;
  margin: 0;
  font-size: 11px;
  line-height: 1.55;
  color: #64748b;
}

.param-desc strong {
  font-weight: 600;
  color: #475569;
}

.field-control {
  width: 100%;
}

.switch-field {
  display: flex;
  align-items: center;
  gap: 8px;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11px;
  color: #64748b;
}

.json-editor :deep(textarea) {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  line-height: 1.6;
}

.field-error {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  margin: 2px 0 0;
  font-size: 11px;
  line-height: 1.5;
  color: #b91c1c;
}

.field-error .el-icon {
  margin-top: 1px;
  flex-shrink: 0;
}

.json-panel {
  margin: 0;
  padding: 11px 12px;
  max-height: 190px;
  overflow: auto;
  border: 1px solid #1e293b;
  border-radius: 9px;
  background: #0f172a;
  color: #e2e8f0;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  line-height: 1.6;
  white-space: pre;
  tab-size: 2;
}

.test-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding-top: 2px;
}

.test-note {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  margin: 0;
  font-size: 11px;
  line-height: 1.55;
  color: #94a3b8;
}

.test-note .el-icon {
  margin-top: 1px;
  flex-shrink: 0;
}

.test-result {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 10px 12px;
  border: 1px solid #e2e8f0;
  border-radius: 10px;
  background: #f8fafc;
}

.test-result.is-success {
  border-color: #a7f3d0;
  background: #f0fdf4;
}

.test-result.is-warning {
  border-color: #fde68a;
  background: #fffbeb;
}

.test-result.is-error {
  border-color: #fecaca;
  background: #fef2f2;
}

.test-result__head {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
}

.test-result.is-success .test-result__head {
  color: #047857;
}

.test-result.is-warning .test-result__head {
  color: #b45309;
}

.test-result.is-error .test-result__head {
  color: #b91c1c;
}

.test-result__head .el-icon {
  flex-shrink: 0;
}

.test-result__head strong {
  font-weight: 650;
}

.test-result__head .latency {
  margin-left: auto;
  padding: 1px 6px;
  border-radius: 5px;
  background: #fff;
  border: 1px solid rgba(15, 23, 42, 0.08);
  font-size: 10.5px;
  font-variant-numeric: tabular-nums;
  color: #64748b;
}

.test-result > p {
  margin: 0;
  font-size: 12px;
  line-height: 1.6;
  color: #475569;
}

.result-json {
  margin-top: 2px;
  overflow: hidden;
  border: 1px solid #1e293b;
  border-radius: 8px;
  background: #0f172a;
}

.result-json__bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 3px 6px 3px 11px;
  border-bottom: 1px solid #1e293b;
  color: #94a3b8;
  font-size: 10.5px;
}

.result-json pre {
  max-height: 220px;
  margin: 0;
  padding: 10px 12px;
  overflow: auto;
  color: #e2e8f0;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  line-height: 1.6;
  white-space: pre;
  tab-size: 2;
}

.detail-missing {
  padding: 36px 20px;
  text-align: center;
  font-size: 13px;
  color: #64748b;
}

.detail-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
}

.detail-footer__note {
  font-size: 11.5px;
  line-height: 1.5;
  color: #94a3b8;
  text-align: left;
}

@media (max-width: 760px) {
  .detail-grid {
    grid-template-columns: minmax(0, 1fr);
    height: auto;
    max-height: 68vh;
    min-height: 0;
  }

  .tool-pane {
    max-height: 230px;
  }

  .tool-detail {
    min-height: 320px;
  }

  .detail-footer {
    flex-direction: column;
    align-items: stretch;
  }

  .detail-footer__note {
    order: 2;
    text-align: center;
  }
}
</style>
