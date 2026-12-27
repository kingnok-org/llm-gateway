import { computed, ref } from 'vue'
import { defineStore } from 'pinia'

import { readAdminToken, writeAdminToken } from '@/api/client'

export const useAdminStore = defineStore('admin', () => {
  const token = ref(readAdminToken())
  const tokenDialogVisible = ref(false)
  const tokenDialogMessage = ref('')

  const hasToken = computed(() => token.value.length > 0)

  /** Show the token dialog in response to an HTTP 401. */
  function handleUnauthorized(): void {
    tokenDialogMessage.value = token.value
      ? '管理员令牌无效或已过期，请重新输入后继续。'
      : '管理 API 需要管理员令牌，请输入 GATEWAY_ADMIN_TOKEN 后继续。'
    tokenDialogVisible.value = true
  }

  /** Open the token dialog from the sidebar. */
  function openTokenDialog(): void {
    tokenDialogMessage.value = token.value
      ? '输入新的管理员令牌即可替换当前令牌；清空令牌后将无法访问受保护的管理 API。'
      : '请输入管理员令牌（对应服务端环境变量 GATEWAY_ADMIN_TOKEN）。'
    tokenDialogVisible.value = true
  }

  /** Persist a new admin token. */
  function saveToken(value: string): void {
    const trimmed = value.trim()
    token.value = trimmed
    writeAdminToken(trimmed)
    tokenDialogVisible.value = false
  }

  /** Remove the stored admin token. */
  function clearToken(): void {
    token.value = ''
    writeAdminToken('')
    tokenDialogVisible.value = false
  }

  function closeTokenDialog(): void {
    tokenDialogVisible.value = false
  }

  return {
    token,
    tokenDialogVisible,
    tokenDialogMessage,
    hasToken,
    handleUnauthorized,
    openTokenDialog,
    saveToken,
    clearToken,
    closeTokenDialog,
  }
})
