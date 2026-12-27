<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { CopyDocument, Key, WarningFilled } from '@element-plus/icons-vue'

const props = defineProps<{
  modelValue: boolean
  apiKey: string
  resourceLabel: string
  providerNames: string[]
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
  closed: []
}>()

const copied = ref(false)
let copiedTimer: number | undefined

const visible = computed({
  get: () => props.modelValue,
  set: (value: boolean) => emit('update:modelValue', value),
})

const endpoint = computed(() =>
  typeof window === 'undefined' ? '/v1' : `${window.location.origin}/v1`,
)

watch(
  () => props.modelValue,
  (open) => {
    if (open) {
      copied.value = false
      if (copiedTimer !== undefined) {
        window.clearTimeout(copiedTimer)
        copiedTimer = undefined
      }
    }
  },
)

onUnmounted(() => {
  if (copiedTimer !== undefined) {
    window.clearTimeout(copiedTimer)
  }
})

async function handleCopy(): Promise<void> {
  try {
    await navigator.clipboard.writeText(props.apiKey)
    copied.value = true
    ElMessage.success('API Key 已复制到剪贴板')
    if (copiedTimer !== undefined) {
      window.clearTimeout(copiedTimer)
    }
    copiedTimer = window.setTimeout(() => {
      copied.value = false
      copiedTimer = undefined
    }, 2000)
  } catch {
    ElMessage.error('复制失败，请手动选中密钥并复制')
  }
}
</script>

<template>
  <el-dialog
    v-model="visible"
    width="620px"
    align-center
    append-to-body
    destroy-on-close
    :close-on-click-modal="false"
    :close-on-press-escape="false"
    :show-close="false"
    class="key-dialog"
    @closed="emit('closed')"
  >
    <template #header>
      <div class="key-dialog-heading">
        <span class="key-dialog-heading__icon">
          <el-icon :size="20"><Key /></el-icon>
        </span>
        <div>
          <h3>API Key 已生成</h3>
          <p>请为{{ resourceLabel }}保存专属访问密钥</p>
        </div>
      </div>
    </template>

    <div class="key-dialog-body">
      <div class="key-dialog-warning" role="alert">
        <el-icon :size="17"><WarningFilled /></el-icon>
        <span>此 API Key 仅展示一次，关闭窗口后无法再次查看，请立即复制并妥善保存。</span>
      </div>

      <div class="key-dialog-field">
        <span class="key-dialog-field__label">API Key</span>
        <div class="key-dialog-key">
          <code class="key-dialog-key__value">{{ apiKey }}</code>
          <el-button
            type="primary"
            :icon="CopyDocument"
            :disabled="!apiKey"
            @click="handleCopy"
          >
            {{ copied ? '已复制' : '复制密钥' }}
          </el-button>
        </div>
      </div>

      <div class="key-dialog-meta">
        <div class="key-dialog-meta__row">
          <span>关联供应商</span>
          <div class="key-dialog-tags">
            <span v-for="name in providerNames" :key="name" class="key-dialog-tag">
              {{ name }}
            </span>
            <span v-if="providerNames.length === 0" class="key-dialog-tag is-muted">未关联</span>
          </div>
        </div>
        <div class="key-dialog-meta__row">
          <span>调用地址</span>
          <code class="key-dialog-endpoint">{{ endpoint }}</code>
        </div>
        <div class="key-dialog-meta__row">
          <span>鉴权方式</span>
          <code class="key-dialog-endpoint">Authorization: Bearer &lt;API Key&gt;</code>
        </div>
      </div>

      <p class="key-dialog-hint">
        该密钥仅可访问所关联供应商下启用的模型；停用对应资源后密钥会立即失效。
      </p>
    </div>

    <template #footer>
      <div class="key-dialog-footer">
        <el-button type="primary" @click="visible = false">我已保存，关闭窗口</el-button>
      </div>
    </template>
  </el-dialog>
</template>

<style scoped>
.key-dialog {
  --el-dialog-padding-primary: 22px;
}

.key-dialog-heading {
  display: flex;
  align-items: center;
  gap: 12px;
}

.key-dialog-heading__icon {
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

.key-dialog-heading h3 {
  margin: 0;
  font-size: 17px;
  font-weight: 650;
  color: #0f172a;
}

.key-dialog-heading p {
  margin: 3px 0 0;
  font-size: 12.5px;
  color: #64748b;
}

.key-dialog-body {
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding-top: 18px;
  border-top: 1px solid #eef2f7;
}

.key-dialog-warning {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 11px 13px;
  border: 1px solid #fde68a;
  border-radius: 10px;
  background: #fffbeb;
  font-size: 12.5px;
  line-height: 1.6;
  color: #92400e;
}

.key-dialog-warning .el-icon {
  flex-shrink: 0;
  margin-top: 2px;
}

.key-dialog-field {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.key-dialog-field__label {
  font-size: 12.5px;
  font-weight: 600;
  color: #334155;
}

.key-dialog-key {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid #dbe3ef;
  border-radius: 11px;
  background: #f8fafc;
}

.key-dialog-key__value {
  flex: 1;
  min-width: 0;
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 12.5px;
  line-height: 1.6;
  color: #1e293b;
  word-break: break-all;
  user-select: all;
}

.key-dialog-meta {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 13px 14px;
  border: 1px solid #e8edf4;
  border-radius: 11px;
  background: #fff;
}

.key-dialog-meta__row {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  font-size: 12px;
  line-height: 1.6;
  color: #64748b;
}

.key-dialog-meta__row > span:first-child {
  width: 72px;
  flex-shrink: 0;
  color: #94a3b8;
}

.key-dialog-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}

.key-dialog-tag {
  display: inline-flex;
  padding: 2px 8px;
  border-radius: 6px;
  background: #eef2ff;
  font-size: 11.5px;
  font-weight: 500;
  color: #4338ca;
}

.key-dialog-tag.is-muted {
  background: #f1f5f9;
  color: #94a3b8;
}

.key-dialog-endpoint {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 11.5px;
  color: #475569;
  word-break: break-all;
}

.key-dialog-hint {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: #94a3b8;
}

.key-dialog-footer {
  display: flex;
  justify-content: flex-end;
}

@media (max-width: 660px) {
  .key-dialog {
    width: calc(100vw - 24px) !important;
  }

  .key-dialog-key {
    flex-direction: column;
    align-items: stretch;
  }

  .key-dialog-meta__row {
    flex-direction: column;
    gap: 3px;
  }

  .key-dialog-meta__row > span:first-child {
    width: auto;
  }
}
</style>
