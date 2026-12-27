<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import type { InputInstance } from 'element-plus'
import { Key, Lock } from '@element-plus/icons-vue'

import { useAdminStore } from '@/stores/admin'

const admin = useAdminStore()
const draft = ref('')
const inputRef = ref<InputInstance | null>(null)

const visible = computed({
  get: () => admin.tokenDialogVisible,
  set: (value: boolean) => {
    if (value) {
      admin.tokenDialogVisible = true
    } else {
      admin.closeTokenDialog()
    }
  },
})

watch(
  () => admin.tokenDialogVisible,
  (open) => {
    if (!open) {
      return
    }
    draft.value = ''
    void nextTick(() => {
      inputRef.value?.focus()
    })
  },
)

function handleSave(): void {
  const token = draft.value.trim()
  if (!token) {
    ElMessage.warning('请输入管理员令牌')
    return
  }
  admin.saveToken(token)
  ElMessage.success('管理员令牌已保存')
}

function handleClear(): void {
  admin.clearToken()
  draft.value = ''
  ElMessage.success('已清除本地管理员令牌')
}
</script>

<template>
  <el-dialog
    v-model="visible"
    width="472px"
    align-center
    append-to-body
    :close-on-click-modal="false"
    class="token-dialog"
  >
    <template #header>
      <div class="token-dialog__header">
        <span class="token-dialog__icon">
          <el-icon :size="20"><Lock /></el-icon>
        </span>
        <div>
          <h3>管理员令牌</h3>
          <p>用于访问 <code>/api/v1</code> 管理接口</p>
        </div>
      </div>
    </template>

    <div class="token-dialog__body">
      <div class="token-dialog__callout" role="status">
        <el-icon :size="16"><Key /></el-icon>
        <span>{{ admin.tokenDialogMessage || '请输入管理员令牌后继续。' }}</span>
      </div>

      <label class="field-label" for="admin-token-input">Bearer Token</label>
      <el-input
        id="admin-token-input"
        ref="inputRef"
        v-model="draft"
        type="password"
        size="large"
        show-password
        autocomplete="off"
        spellcheck="false"
        maxlength="512"
        placeholder="粘贴服务端 GATEWAY_ADMIN_TOKEN 的值"
        @keyup.enter="handleSave"
      />
      <p class="field-hint">
        令牌仅保存在当前浏览器的 localStorage 中，并在请求时通过
        <code>Authorization: Bearer</code> 发送，不会上传到其他位置。
      </p>
    </div>

    <template #footer>
      <div class="token-dialog__footer">
        <el-button
          v-if="admin.hasToken"
          type="danger"
          text
          class="token-dialog__clear"
          @click="handleClear"
        >
          清除本地令牌
        </el-button>
        <span v-else />

        <div class="token-dialog__actions">
          <el-button @click="admin.closeTokenDialog()">取消</el-button>
          <el-button type="primary" :disabled="!draft.trim()" @click="handleSave">保存令牌</el-button>
        </div>
      </div>
    </template>
  </el-dialog>
</template>

<style scoped>
.token-dialog__header {
  display: flex;
  align-items: center;
  gap: 12px;
}

.token-dialog__icon {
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

.token-dialog__header h3 {
  margin: 0;
  font-size: 17px;
  font-weight: 650;
  color: #0f172a;
}

.token-dialog__header p {
  margin: 3px 0 0;
  font-size: 12.5px;
  color: #64748b;
}

.token-dialog__header code,
.field-hint code {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 0.92em;
  padding: 1px 5px;
  border-radius: 5px;
  background: #f1f5f9;
  color: #4338ca;
}

.token-dialog__body {
  display: flex;
  flex-direction: column;
}

.token-dialog__callout {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 11px 13px;
  margin-bottom: 18px;
  border-radius: 10px;
  border: 1px solid #fde68a;
  background: #fffbeb;
  color: #92400e;
  font-size: 13px;
  line-height: 1.55;
}

.token-dialog__callout .el-icon {
  margin-top: 2px;
  flex-shrink: 0;
}

.field-label {
  margin-bottom: 7px;
  font-size: 13px;
  font-weight: 600;
  color: #334155;
}

.field-hint {
  margin: 10px 0 0;
  font-size: 12.5px;
  line-height: 1.65;
  color: #64748b;
}

.token-dialog__footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.token-dialog__actions {
  display: flex;
  gap: 8px;
}

.token-dialog__clear {
  padding-left: 0;
}
</style>
