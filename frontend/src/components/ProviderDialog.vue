<script setup lang="ts">
import { computed, nextTick, reactive, ref, watch } from 'vue'
import { ElMessage, ElNotification } from 'element-plus'
import type { FormInstance, FormRules } from 'element-plus'
import { Check, CircleCheck, Connection, EditPen, Plus, WarningFilled } from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type {
  CreateProviderRequest,
  ProviderKind,
  ProviderResponse,
  TestProviderRequest,
  UpdateProviderRequest,
} from '@/api/types'
import {
  DEFAULT_PRESET_ID,
  KIND_MODEL_SUGGESTIONS,
  KIND_OPTIONS,
  PROVIDER_PRESETS,
  findPreset,
} from '@/constants/providers'
import type { PresetId, ProviderPreset } from '@/constants/providers'
import { useProviderStore } from '@/stores/providers'

/** Local form state; API payload types come from the generated OpenAPI schema. */
interface ProviderFormModel {
  name: string
  kind: ProviderKind
  base_url: string
  api_key: string
  models: string[]
  enabled: boolean
  timeout_secs: number
}

type RuleCallback = (error?: string | Error) => void

interface ProbeFeedback {
  type: 'success' | 'warning' | 'error'
  text: string
}

const props = defineProps<{
  modelValue: boolean
  provider: ProviderResponse | null
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
  saved: [provider: ProviderResponse]
}>()

const store = useProviderStore()
const formRef = ref<FormInstance>()
const submitting = ref(false)
const testing = ref(false)
const fetchedModels = ref<string[]>([])
const testFeedback = ref<ProbeFeedback | null>(null)
const selectedPresetId = ref<PresetId | null>(DEFAULT_PRESET_ID)
let probeSequence = 0

const form = reactive<ProviderFormModel>({
  name: '',
  kind: 'openai',
  base_url: '',
  api_key: '',
  models: [],
  enabled: true,
  timeout_secs: 60,
})

const visible = computed({
  get: () => props.modelValue,
  set: (value: boolean) => emit('update:modelValue', value),
})

const isEditing = computed(() => props.provider !== null)
const activePreset = computed<ProviderPreset | null>(() => {
  if (selectedPresetId.value === null) {
    return null
  }
  return findPreset(selectedPresetId.value) ?? null
})

const apiKeyRequired = computed(() => !isEditing.value && (activePreset.value?.requiresKey ?? false))

const apiKeyPlaceholder = computed(() => {
  if (isEditing.value) {
    const masked = props.provider?.api_key_masked
    return masked ? `已保存：${masked}（留空保持不变）` : '当前未设置 API Key（留空保持不变）'
  }
  return apiKeyRequired.value ? '请输入上游 API Key' : '可选：本地或无需鉴权的上游可留空'
})

const apiKeyHint = computed(() => {
  if (isEditing.value) {
    return props.provider?.api_key_masked
      ? '留空将保留已保存的密钥；输入新值将替换密钥并重新加密存储。'
      : '当前供应商没有保存密钥；输入新值后将加密存储。'
  }
  if (apiKeyRequired.value) {
    return '必填。密钥将使用 AES-256-GCM 加密后入库，接口仅返回脱敏提示。'
  }
  return '可留空。密钥将使用 AES-256-GCM 加密后入库，接口仅返回脱敏提示。'
})

const baseUrlHint = computed(() => {
  switch (form.kind) {
    case 'anthropic':
      return '填写 Anthropic 根地址（如 https://api.anthropic.com），网关会自动拼接 /v1/messages。'
    case 'gemini':
      return '填写 Gemini 根地址（如 https://generativelanguage.googleapis.com），网关会自动拼接 /v1beta/models/...。'
    case 'ollama':
      return '填写 Ollama 的 OpenAI 兼容地址（通常以 /v1 结尾）。仅 Ollama 类型允许访问 localhost。'
    default:
      return '填写 OpenAI 兼容根地址（通常以 /v1 结尾），网关会调用 {Base URL}/chat/completions 与 /models。'
  }
})

const modelSuggestions = computed<string[]>(() => {
  const seen = new Set<string>()
  const result: string[] = []
  const add = (models: readonly string[]) => {
    for (const model of models) {
      if (!seen.has(model)) {
        seen.add(model)
        result.push(model)
      }
    }
  }
  add(fetchedModels.value)
  if (activePreset.value) {
    add(activePreset.value.models)
  }
  add(KIND_MODEL_SUGGESTIONS[form.kind])
  add(form.models)
  return result
})

function validateBaseUrl(_rule: unknown, value: unknown, callback: RuleCallback): void {
  const raw = typeof value === 'string' ? value.trim() : ''
  if (!raw) {
    callback(new Error('请输入 Base URL'))
    return
  }
  try {
    const url = new URL(raw)
    if (url.protocol !== 'http:' && url.protocol !== 'https:') {
      callback(new Error('Base URL 仅支持 http 或 https 协议'))
      return
    }
    if (url.username || url.password) {
      callback(new Error('Base URL 不能包含用户名或密码'))
      return
    }
    if (url.search || url.hash) {
      callback(new Error('Base URL 不能包含查询参数或锚点'))
      return
    }
  } catch {
    callback(new Error('请输入合法的地址，例如 https://api.openai.com/v1'))
    return
  }
  callback()
}

function validateApiKey(_rule: unknown, value: unknown, callback: RuleCallback): void {
  const key = typeof value === 'string' ? value.trim() : ''
  if (apiKeyRequired.value && !key) {
    callback(new Error('该供应商需要填写 API Key'))
    return
  }
  callback()
}

const rules: FormRules<ProviderFormModel> = {
  name: [
    { required: true, message: '请输入供应商名称', trigger: 'blur' },
    { max: 64, message: '名称不能超过 64 个字符', trigger: 'blur' },
  ],
  base_url: [{ validator: validateBaseUrl, trigger: 'blur' }],
  models: [{ type: 'array', required: true, min: 1, message: '至少添加一个模型', trigger: 'change' }],
  api_key: [{ validator: validateApiKey, trigger: 'blur' }],
  timeout_secs: [
    { type: 'number', required: true, min: 1, max: 600, message: '超时时间需在 1 到 600 秒之间', trigger: 'change' },
  ],
}

function resetProbe(): void {
  probeSequence += 1
  testing.value = false
  fetchedModels.value = []
  testFeedback.value = null
}

function applyPreset(preset: ProviderPreset): void {
  selectedPresetId.value = preset.id
  form.name = preset.defaultName
  form.kind = preset.kind
  form.base_url = preset.baseUrl
  form.models = [...preset.models]
  form.api_key = ''
  form.timeout_secs = 60
  form.enabled = true
  resetProbe()
  void nextTick(() => {
    formRef.value?.clearValidate()
  })
}

function fillFromProvider(provider: ProviderResponse): void {
  selectedPresetId.value = null
  form.name = provider.name
  form.kind = provider.kind
  form.base_url = provider.base_url
  form.models = [...provider.models]
  form.api_key = ''
  form.timeout_secs = provider.timeout_secs
  form.enabled = provider.enabled
  resetProbe()
}

watch(
  () => props.modelValue,
  (open) => {
    if (!open) {
      resetProbe()
      return
    }
    submitting.value = false
    if (props.provider) {
      fillFromProvider(props.provider)
    } else {
      const preset = findPreset(DEFAULT_PRESET_ID) ?? PROVIDER_PRESETS[0]
      if (preset) {
        applyPreset(preset)
      }
    }
    void nextTick(() => {
      formRef.value?.clearValidate()
    })
  },
)

watch(
  () => [form.kind, form.base_url] as const,
  () => {
    resetProbe()
  },
)

function normalizeModels(models: readonly string[]): string[] {
  const result: string[] = []
  const seen = new Set<string>()
  for (const item of models) {
    const model = item.trim()
    if (model && !seen.has(model)) {
      seen.add(model)
      result.push(model)
    }
  }
  return result
}

async function handleSubmit(): Promise<void> {
  const instance = formRef.value
  if (!instance || submitting.value) {
    return
  }
  try {
    await instance.validate()
  } catch {
    return
  }
  const models = normalizeModels(form.models)
  if (models.length === 0) {
    ElMessage.warning('至少添加一个模型')
    return
  }

  submitting.value = true
  try {
    const common = {
      name: form.name.trim(),
      kind: form.kind,
      base_url: form.base_url.trim(),
      models,
      enabled: form.enabled,
      timeout_secs: form.timeout_secs,
    }
    const apiKey = form.api_key.trim()
    let saved: ProviderResponse
    if (props.provider) {
      const payload: UpdateProviderRequest = {
        ...common,
        ...(apiKey ? { api_key: apiKey } : {}),
      }
      saved = await store.updateProvider(props.provider.id, payload)
      ElMessage.success(`已更新「${saved.name}」`)
    } else {
      const payload: CreateProviderRequest = {
        ...common,
        api_key: apiKey,
      }
      saved = await store.createProvider(payload)
      ElMessage.success(`已添加「${saved.name}」，现在可以通过 /v1 接口调用`)
    }
    emit('saved', saved)
    visible.value = false
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    submitting.value = false
  }
}

async function handleTestConnection(): Promise<void> {
  const instance = formRef.value
  if (!instance || testing.value || submitting.value) {
    return
  }
  try {
    await instance.validateField(['base_url', 'api_key', 'timeout_secs'])
  } catch {
    return
  }

  const sequence = ++probeSequence
  testing.value = true
  fetchedModels.value = []
  testFeedback.value = null

  const apiKey = form.api_key.trim()
  const payload: TestProviderRequest = {
    kind: form.kind,
    base_url: form.base_url.trim(),
    timeout_secs: form.timeout_secs,
    ...(apiKey ? { api_key: apiKey } : {}),
    ...(props.provider && !apiKey ? { provider_id: props.provider.id } : {}),
  }

  try {
    const result = await store.testProviderDraft(payload)
    if (sequence !== probeSequence) {
      return
    }
    const models = normalizeModels(result.models ?? [])
    fetchedModels.value = models
    const detail = `${result.message} · 耗时 ${result.latency_ms} ms`
    if (result.ok) {
      if (models.length > 0) {
        testFeedback.value = {
          type: 'success',
          text: `连接成功 · 获取 ${models.length} 个模型 · 耗时 ${result.latency_ms} ms`,
        }
        ElNotification({
          title: '连接成功',
          message: `${detail}，模型已加入模型列表下拉选项`,
          type: 'success',
          duration: 4500,
          position: 'top-right',
        })
      } else {
        testFeedback.value = {
          type: 'success',
          text: `连接成功 · 耗时 ${result.latency_ms} ms`,
        }
        ElNotification({
          title: '连接成功',
          message: detail,
          type: 'success',
          duration: 4500,
          position: 'top-right',
        })
      }
    } else {
      testFeedback.value = { type: 'warning', text: detail }
      ElNotification({
        title: '连接失败',
        message: detail,
        type: 'warning',
        duration: 6500,
        position: 'top-right',
      })
    }
  } catch (error: unknown) {
    if (sequence !== probeSequence) {
      return
    }
    const message = getErrorMessage(error)
    testFeedback.value = { type: 'error', text: message }
    ElMessage.error(message)
  } finally {
    if (sequence === probeSequence) {
      testing.value = false
    }
  }
}

function handleKindChange(kind: ProviderKind): void {
  if (selectedPresetId.value === null) {
    return
  }
  const preset = findPreset(selectedPresetId.value)
  if (!preset || preset.kind !== kind) {
    selectedPresetId.value = null
  }
}
</script>

<template>
  <el-dialog
    v-model="visible"
    width="740px"
    align-center
    append-to-body
    :close-on-click-modal="false"
    :close-on-press-escape="!submitting"
    :show-close="!submitting"
    class="provider-dialog"
  >
    <template #header>
      <div class="dialog-heading">
        <span class="dialog-heading__icon">
          <el-icon :size="19">
            <EditPen v-if="isEditing" />
            <Plus v-else />
          </el-icon>
        </span>
        <div>
          <h3>{{ isEditing ? '编辑供应商' : '添加供应商' }}</h3>
          <p>
            {{
              isEditing
                ? '更新上游地址、模型与密钥；未填写的 API Key 将保持不变。'
                : '选择模板快速填充，或配置任意 OpenAI 兼容接口。'
            }}
          </p>
        </div>
      </div>
    </template>

    <div class="dialog-body">
      <section v-if="!isEditing" class="preset-section" aria-label="供应商模板">
        <div class="section-title">
          <span>快速模板</span>
          <small>选中后仍可自由修改所有字段</small>
        </div>
        <div class="preset-grid">
          <button
            v-for="preset in PROVIDER_PRESETS"
            :key="preset.id"
            type="button"
            class="preset-card"
            :class="{ 'is-selected': selectedPresetId === preset.id }"
            :aria-pressed="selectedPresetId === preset.id"
            @click="applyPreset(preset)"
          >
            <span class="preset-mark" :style="{ color: preset.color, background: preset.soft }">
              {{ preset.monogram }}
            </span>
            <span class="preset-text">
              <strong>{{ preset.label }}</strong>
              <small>{{ preset.tagline }}</small>
            </span>
            <span v-if="selectedPresetId === preset.id" class="preset-check">
              <el-icon :size="11"><Check /></el-icon>
            </span>
          </button>
        </div>
      </section>

      <el-form
        ref="formRef"
        :model="form"
        :rules="rules"
        label-position="top"
        class="provider-form"
        @submit.prevent
      >
        <div class="form-grid">
          <el-form-item label="供应商名称" prop="name">
            <el-input
              v-model="form.name"
              maxlength="64"
              placeholder="例如：DeepSeek 生产环境"
              autocomplete="off"
            />
          </el-form-item>

          <el-form-item label="供应商类型" prop="kind">
            <el-select
              v-model="form.kind"
              class="w-full"
              placeholder="选择协议类型"
              @change="handleKindChange"
            >
              <el-option
                v-for="option in KIND_OPTIONS"
                :key="option.value"
                :label="option.label"
                :value="option.value"
              >
                <span class="kind-option">
                  <span class="kind-option__mono">{{ option.monogram }}</span>
                  {{ option.label }}
                </span>
              </el-option>
            </el-select>
            <p class="form-hint">类型决定上游协议适配与鉴权方式。</p>
          </el-form-item>

          <el-form-item class="span-2" label="Base URL" prop="base_url">
            <el-input
              v-model="form.base_url"
              placeholder="https://api.example.com/v1"
              spellcheck="false"
              autocomplete="off"
            />
            <p class="form-hint">{{ baseUrlHint }}</p>
          </el-form-item>

          <el-form-item class="span-2" label="API Key" prop="api_key">
            <el-input
              v-model="form.api_key"
              type="password"
              show-password
              autocomplete="new-password"
              spellcheck="false"
              :placeholder="apiKeyPlaceholder"
            />
            <p class="form-hint">{{ apiKeyHint }}</p>
          </el-form-item>

          <el-form-item class="span-2" label="模型列表" prop="models">
            <el-select
              v-model="form.models"
              class="w-full"
              multiple
              filterable
              allow-create
              default-first-option
              :reserve-keyword="false"
              :loading="testing"
              placeholder="输入模型名后按回车添加"
              no-data-text="输入模型名后按回车添加"
            >
              <el-option
                v-for="model in modelSuggestions"
                :key="model"
                :label="model"
                :value="model"
              />
            </el-select>
            <p v-if="testFeedback" class="test-feedback" :class="`is-${testFeedback.type}`">
              <el-icon :size="14">
                <CircleCheck v-if="testFeedback.type === 'success'" />
                <WarningFilled v-else />
              </el-icon>
              <span>{{ testFeedback.text }}</span>
            </p>
            <p v-else class="form-hint">
              点击「连接测试」可自动获取上游模型并加入下拉选项；客户端请求中的 <code>model</code>
              字段按这里的名称路由，至少添加一个，支持输入自定义模型名。
            </p>
          </el-form-item>

          <el-form-item label="请求超时（秒）" prop="timeout_secs">
            <el-input-number
              v-model="form.timeout_secs"
              class="w-full"
              :min="1"
              :max="600"
              :step="5"
              controls-position="right"
            />
            <p class="form-hint">单次上游调用超时，允许范围 1–600 秒。</p>
          </el-form-item>

          <el-form-item label="启用状态">
            <div class="switch-row">
              <el-switch v-model="form.enabled" />
              <span>{{ form.enabled ? '启用后立即参与路由' : '停用后不接收 /v1 流量' }}</span>
            </div>
            <p class="form-hint">停用不会删除配置，可随时重新开启。</p>
          </el-form-item>
        </div>
      </el-form>
    </div>

    <template #footer>
      <div class="dialog-footer">
        <span class="dialog-footer__note">
          <template v-if="isEditing">上游密钥仅以脱敏形式展示</template>
          <template v-else>保存后立即生效，无需重启网关</template>
        </span>
        <div class="dialog-footer__actions">
          <el-button :disabled="submitting" @click="visible = false">取消</el-button>
          <el-button
            :icon="Connection"
            :loading="testing"
            :disabled="submitting"
            @click="handleTestConnection"
          >
            连接测试
          </el-button>
          <el-button type="primary" :loading="submitting" :disabled="testing" @click="handleSubmit">
            {{ isEditing ? '保存修改' : '创建供应商' }}
          </el-button>
        </div>
      </div>
    </template>
  </el-dialog>
</template>

<style scoped>
.dialog-heading {
  display: flex;
  align-items: center;
  gap: 12px;
}

.dialog-heading__icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 42px;
  height: 42px;
  border-radius: 12px;
  color: #4f46e5;
  background: linear-gradient(135deg, #eef2ff, #e0e7ff);
  flex-shrink: 0;
}

.dialog-heading h3 {
  margin: 0;
  font-size: 17px;
  font-weight: 650;
  color: #0f172a;
}

.dialog-heading p {
  margin: 3px 0 0;
  font-size: 12.5px;
  color: #64748b;
}

.dialog-body {
  display: flex;
  flex-direction: column;
  gap: 22px;
}

.section-title {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 10px;
}

.section-title span {
  font-size: 13px;
  font-weight: 600;
  color: #334155;
}

.section-title small {
  font-size: 12px;
  color: #94a3b8;
}

.preset-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 9px;
}

.preset-card {
  position: relative;
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
  padding: 10px 11px;
  border: 1px solid #e2e8f0;
  border-radius: 11px;
  background: #fff;
  text-align: left;
  cursor: pointer;
  transition:
    border-color 0.16s ease,
    box-shadow 0.16s ease,
    background 0.16s ease,
    transform 0.16s ease;
}

.preset-card:hover {
  border-color: #c7d2fe;
  background: #fafbff;
  transform: translateY(-1px);
  box-shadow: 0 6px 16px rgba(15, 23, 42, 0.06);
}

.preset-card:focus-visible {
  outline: 2px solid #818cf8;
  outline-offset: 2px;
}

.preset-card.is-selected {
  border-color: #6366f1;
  background: #f5f3ff;
  box-shadow: 0 0 0 2px rgba(99, 102, 241, 0.14);
}

.preset-mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: 9px;
  font-size: 11px;
  font-weight: 750;
  letter-spacing: -0.02em;
  flex-shrink: 0;
}

.preset-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.3;
}

.preset-text strong {
  font-size: 12.5px;
  font-weight: 600;
  color: #1e293b;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.preset-text small {
  margin-top: 2px;
  font-size: 10.5px;
  color: #94a3b8;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.preset-check {
  position: absolute;
  top: 6px;
  right: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  color: #fff;
  background: #6366f1;
}

.provider-form {
  padding-top: 18px;
  border-top: 1px solid #eef2f7;
}

.form-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  column-gap: 16px;
}

.span-2 {
  grid-column: span 2;
}

.provider-form :deep(.el-form-item) {
  margin-bottom: 18px;
}

.provider-form :deep(.el-form-item__label) {
  padding-bottom: 5px;
  font-size: 12.5px;
  font-weight: 600;
  line-height: 1.4;
  color: #334155;
}

.provider-form :deep(.el-form-item__error) {
  padding-top: 4px;
  font-size: 11.5px;
}

.form-hint {
  width: 100%;
  margin: 6px 0 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: #8a99ad;
}

.test-feedback {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  width: 100%;
  margin: 6px 0 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: #64748b;
}

.test-feedback .el-icon {
  margin-top: 2px;
  flex-shrink: 0;
}

.test-feedback.is-success {
  color: #047857;
}

.test-feedback.is-warning {
  color: #b45309;
}

.test-feedback.is-error {
  color: #b91c1c;
}

.form-hint code {
  padding: 1px 4px;
  border-radius: 4px;
  background: #f1f5f9;
  color: #4338ca;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 0.94em;
}

.switch-row {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 32px;
  font-size: 12.5px;
  color: #475569;
}

.kind-option {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.kind-option__mono {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 26px;
  height: 20px;
  padding: 0 4px;
  border-radius: 5px;
  background: #eef2ff;
  color: #4338ca;
  font-size: 9.5px;
  font-weight: 700;
}

.dialog-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
}

.dialog-footer__note {
  font-size: 11.5px;
  color: #94a3b8;
  text-align: left;
}

.dialog-footer__actions {
  display: flex;
  gap: 8px;
  flex-shrink: 0;
}

@media (max-width: 660px) {
  .preset-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .form-grid {
    grid-template-columns: minmax(0, 1fr);
  }

  .span-2 {
    grid-column: auto;
  }

  .dialog-footer {
    flex-direction: column-reverse;
    align-items: stretch;
  }

  .dialog-footer__note {
    text-align: center;
  }

  .dialog-footer__actions {
    justify-content: flex-end;
  }
}
</style>
