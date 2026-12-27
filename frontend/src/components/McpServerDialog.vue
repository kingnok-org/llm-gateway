<script setup lang="ts">
import { computed, nextTick, reactive, ref, watch } from 'vue'
import { ElMessage, ElNotification } from 'element-plus'
import type { FormInstance, FormRules } from 'element-plus'
import {
  CircleCheck,
  Connection,
  EditPen,
  Plus,
  WarningFilled,
} from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type {
  CreateMcpServerRequest,
  McpServerResponse,
  McpTool,
  TestMcpServerRequest,
  UpdateMcpServerRequest,
} from '@/api/types'
import { useMcpStore } from '@/stores/mcp'

/** Local form state; API payload types come from the generated OpenAPI schema. */
interface McpServerFormModel {
  name: string
  description: string
  url: string
  auth_token: string
  enabled: boolean
  timeout_secs: number
}

type RuleCallback = (error?: string | Error) => void

interface ProbeFeedback {
  type: 'success' | 'warning' | 'error'
  text: string
  tools: McpTool[]
}

const NAME_PATTERN = /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/i

const props = defineProps<{
  modelValue: boolean
  server: McpServerResponse | null
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
  saved: [server: McpServerResponse]
}>()

const store = useMcpStore()
const formRef = ref<FormInstance>()
const submitting = ref(false)
const testing = ref(false)
const testFeedback = ref<ProbeFeedback | null>(null)
let probeSequence = 0

const form = reactive<McpServerFormModel>({
  name: '',
  description: '',
  url: '',
  auth_token: '',
  enabled: true,
  timeout_secs: 30,
})

const visible = computed({
  get: () => props.modelValue,
  set: (value: boolean) => emit('update:modelValue', value),
})

const isEditing = computed(() => props.server !== null)

const tokenPlaceholder = computed(() => {
  if (isEditing.value) {
    const masked = props.server?.auth_token_masked
    return masked ? `已保存：${masked}（留空保持不变）` : '当前未设置访问令牌（留空保持不变）'
  }
  return '可选：上游 MCP 服务要求鉴权时填写 Bearer Token'
})

const tokenHint = computed(() => {
  if (isEditing.value) {
    return props.server?.auth_token_masked
      ? '留空将保留已保存的访问令牌；输入新值将替换令牌并重新发现工具。'
      : '当前 MCP 服务没有保存访问令牌；输入新值后将加密存储。'
  }
  return '可留空。令牌使用 AES-256-GCM 加密存储，接口仅返回脱敏末四位提示。'
})

function normalizeName(raw: string): string {
  return raw.trim().toLowerCase()
}

function validateName(_rule: unknown, value: unknown, callback: RuleCallback): void {
  const name = typeof value === 'string' ? normalizeName(value) : ''
  if (!name) {
    callback(new Error('请输入 MCP 服务名称'))
    return
  }
  if (name.length > 64) {
    callback(new Error('名称不能超过 64 个字符'))
    return
  }
  if (!NAME_PATTERN.test(name)) {
    callback(
      new Error('仅支持小写字母、数字和连字符，需以字母或数字开头和结尾'),
    )
    return
  }
  callback()
}

function validateUrl(_rule: unknown, value: unknown, callback: RuleCallback): void {
  const raw = typeof value === 'string' ? value.trim() : ''
  if (!raw) {
    callback(new Error('请输入 MCP 端点 URL'))
    return
  }
  try {
    const url = new URL(raw)
    if (url.protocol !== 'http:' && url.protocol !== 'https:') {
      callback(new Error('MCP URL 仅支持 http 或 https 协议'))
      return
    }
    if (url.username || url.password) {
      callback(new Error('MCP URL 不能包含用户名或密码'))
      return
    }
    if (url.search || url.hash) {
      callback(new Error('MCP URL 不能包含查询参数或锚点'))
      return
    }
  } catch {
    callback(new Error('请输入合法的地址，例如 https://mcp.example.com/mcp'))
    return
  }
  callback()
}

function validateAuthToken(_rule: unknown, value: unknown, callback: RuleCallback): void {
  const token = typeof value === 'string' ? value.trim() : ''
  if (!token) {
    callback()
    return
  }
  if (token.length > 4096) {
    callback(new Error('访问令牌不能超过 4096 个字符'))
    return
  }
  if (/\s/.test(token)) {
    callback(new Error('访问令牌不能包含空白字符'))
    return
  }
  callback()
}

const rules: FormRules<McpServerFormModel> = {
  name: [{ validator: validateName, trigger: 'blur' }],
  description: [{ max: 500, message: '描述不能超过 500 个字符', trigger: 'blur' }],
  url: [{ validator: validateUrl, trigger: 'blur' }],
  auth_token: [{ validator: validateAuthToken, trigger: 'blur' }],
  timeout_secs: [
    {
      type: 'number',
      required: true,
      min: 1,
      max: 600,
      message: '超时时间需在 1 到 600 秒之间',
      trigger: 'change',
    },
  ],
}

function resetProbe(): void {
  probeSequence += 1
  testing.value = false
  testFeedback.value = null
}

function fillFromServer(server: McpServerResponse): void {
  form.name = server.name
  form.description = server.description
  form.url = server.url
  form.auth_token = ''
  form.timeout_secs = server.timeout_secs
  form.enabled = server.enabled
  resetProbe()
}

function resetForCreate(): void {
  form.name = ''
  form.description = ''
  form.url = ''
  form.auth_token = ''
  form.timeout_secs = 30
  form.enabled = true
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
    if (props.server) {
      fillFromServer(props.server)
    } else {
      resetForCreate()
    }
    void nextTick(() => {
      formRef.value?.clearValidate()
    })
  },
)

watch(
  () => [form.url, form.auth_token] as const,
  () => {
    resetProbe()
  },
)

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

  submitting.value = true
  try {
    const common = {
      name: normalizeName(form.name),
      description: form.description.trim(),
      url: form.url.trim(),
      enabled: form.enabled,
      timeout_secs: form.timeout_secs,
    }
    const token = form.auth_token.trim()
    let saved: McpServerResponse
    if (props.server) {
      const payload: UpdateMcpServerRequest = {
        ...common,
        ...(token ? { auth_token: token } : {}),
      }
      saved = await store.updateServer(props.server.id, payload)
      ElMessage.success(`已更新「${saved.name}」`)
    } else {
      const payload: CreateMcpServerRequest = {
        ...common,
        ...(token ? { auth_token: token } : {}),
      }
      saved = await store.createServer(payload)
      ElMessage.success(
        saved.tools.length > 0
          ? `已登记「${saved.name}」，发现 ${saved.tools.length} 个 MCP 工具`
          : `已登记「${saved.name}」，工具发现将在上游可用后完成`,
      )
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
    await instance.validateField(['url', 'auth_token', 'timeout_secs'])
  } catch {
    return
  }

  const sequence = ++probeSequence
  testing.value = true
  testFeedback.value = null

  const token = form.auth_token.trim()
  const payload: TestMcpServerRequest = {
    url: form.url.trim(),
    timeout_secs: form.timeout_secs,
    ...(token ? { auth_token: token } : {}),
    ...(props.server && !token ? { mcp_server_id: props.server.id } : {}),
  }

  try {
    const result = await store.testServerDraft(payload)
    if (sequence !== probeSequence) {
      return
    }
    const detail = `${result.message} · 耗时 ${result.latency_ms} ms`
    if (result.ok) {
      testFeedback.value = {
        type: 'success',
        text: `连接成功 · 发现 ${result.tool_count} 个 MCP 工具 · 耗时 ${result.latency_ms} ms`,
        tools: result.tools,
      }
      ElNotification({
        title: 'MCP 连接成功',
        message: detail,
        type: 'success',
        duration: 4500,
        position: 'top-right',
      })
    } else {
      testFeedback.value = { type: 'warning', text: detail, tools: [] }
      ElNotification({
        title: 'MCP 连接失败',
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
    testFeedback.value = { type: 'error', text: message, tools: [] }
    ElMessage.error(message)
  } finally {
    if (sequence === probeSequence) {
      testing.value = false
    }
  }
}
</script>

<template>
  <el-dialog
    v-model="visible"
    width="700px"
    align-center
    append-to-body
    :close-on-click-modal="false"
    :close-on-press-escape="!submitting"
    :show-close="!submitting"
    class="mcp-server-dialog"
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
          <h3>{{ isEditing ? '编辑 MCP 服务' : '登记 MCP 服务' }}</h3>
          <p>
            {{
              isEditing
                ? '更新端点、访问令牌与超时；未填写的访问令牌将保持不变。'
                : '填写提供 MCP 服务的 Streamable HTTP 端点，保存后自动发现工具。'
            }}
          </p>
        </div>
      </div>
    </template>

    <div class="dialog-body">
      <el-form
        ref="formRef"
        :model="form"
        :rules="rules"
        label-position="top"
        class="mcp-form"
        @submit.prevent
      >
        <div class="form-grid">
          <el-form-item label="服务名称" prop="name">
            <el-input
              v-model="form.name"
              maxlength="64"
              placeholder="例如：docs-hub"
              autocomplete="off"
              spellcheck="false"
            />
            <p class="form-hint">
              小写字母、数字和连字符，唯一且作为工具命名空间；工具对外暴露为
              <code>{服务名}__{工具名}</code>。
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
            <p class="form-hint">单次 MCP 握手、发现与工具调用超时，范围 1–600 秒。</p>
          </el-form-item>

          <el-form-item class="span-2" label="MCP 端点 URL" prop="url">
            <el-input
              v-model="form.url"
              placeholder="https://mcp.example.com/mcp"
              spellcheck="false"
              autocomplete="off"
            />
            <p class="form-hint">
              上游 MCP 服务的 Streamable HTTP 端点（JSON-RPC 2.0 over HTTP POST）。支持
              <code>http://127.0.0.1:3000/mcp</code> 形式的本机服务；私网地址默认拒绝。
            </p>
          </el-form-item>

          <el-form-item class="span-2" label="访问令牌（Bearer Token）" prop="auth_token">
            <el-input
              v-model="form.auth_token"
              type="password"
              show-password
              autocomplete="new-password"
              spellcheck="false"
              :placeholder="tokenPlaceholder"
            />
            <p class="form-hint">{{ tokenHint }}</p>
          </el-form-item>

          <el-form-item class="span-2" label="服务描述" prop="description">
            <el-input
              v-model="form.description"
              type="textarea"
              :rows="2"
              maxlength="500"
              show-word-limit
              resize="none"
              placeholder="可选：说明该 MCP 服务提供的能力，方便其他用户识别"
            />
          </el-form-item>

          <el-form-item label="启用状态">
            <div class="switch-row">
              <el-switch v-model="form.enabled" />
              <span>{{ form.enabled ? '启用后出现在 /v1 目录并可通过统一端点调用' : '停用后对数据面隐藏，配置仍保留' }}</span>
            </div>
            <p class="form-hint">停用不会删除已发现的工具缓存，可随时重新开启。</p>
          </el-form-item>

          <el-form-item v-if="testFeedback" label="连接测试结果" class="probe-item">
            <div class="test-feedback" :class="`is-${testFeedback.type}`">
              <el-icon :size="15">
                <CircleCheck v-if="testFeedback.type === 'success'" />
                <WarningFilled v-else />
              </el-icon>
              <span>{{ testFeedback.text }}</span>
            </div>
            <div v-if="testFeedback.tools.length > 0" class="probe-tools">
              <span
                v-for="tool in testFeedback.tools"
                :key="tool.name"
                class="probe-tool"
                :title="tool.description || tool.name"
              >
                <strong>{{ tool.name }}</strong>
                <small v-if="tool.title">{{ tool.title }}</small>
              </span>
            </div>
          </el-form-item>
        </div>
      </el-form>
    </div>

    <template #footer>
      <div class="dialog-footer">
        <span class="dialog-footer__note">
          <template v-if="isEditing">访问令牌仅以脱敏形式展示</template>
          <template v-else>保存后自动尝试 tools/list 发现工具，不泄露上游错误体</template>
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
            {{ isEditing ? '保存修改' : '登记并发现工具' }}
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
  color: #0f766e;
  background: linear-gradient(135deg, #ecfeff, #cffafe);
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

.mcp-form {
  padding-top: 4px;
}

.form-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  column-gap: 16px;
}

.span-2 {
  grid-column: span 2;
}

.mcp-form :deep(.el-form-item) {
  margin-bottom: 18px;
}

.mcp-form :deep(.el-form-item__label) {
  padding-bottom: 5px;
  font-size: 12.5px;
  font-weight: 600;
  line-height: 1.4;
  color: #334155;
}

.mcp-form :deep(.el-form-item__error) {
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

.form-hint code {
  padding: 1px 4px;
  border-radius: 4px;
  background: #f1f5f9;
  color: #0f766e;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 0.94em;
}

.switch-row {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 32px;
  font-size: 12.5px;
  line-height: 1.5;
  color: #475569;
}

.test-feedback {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  width: 100%;
  font-size: 12px;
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

.probe-tools {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  width: 100%;
  margin-top: 8px;
}

.probe-tool {
  display: inline-flex;
  align-items: baseline;
  gap: 5px;
  max-width: 100%;
  padding: 3px 8px;
  border: 1px solid #ccfbf1;
  border-radius: 6px;
  background: #f0fdfa;
  color: #0f766e;
  font-size: 11px;
  line-height: 1.5;
}

.probe-tool strong {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-weight: 600;
}

.probe-tool small {
  font-size: 10.5px;
  color: #64748b;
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
