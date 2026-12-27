<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { RouterLink, RouterView, useRoute } from 'vue-router'
import {
  Connection,
  Document,
  Grid,
  Key,
  OfficeBuilding,
  Refresh,
  Setting,
  Share,
  User,
} from '@element-plus/icons-vue'

import { getHealth } from '@/api/providers'
import type { HealthResponse } from '@/api/types'
import { useAdminStore } from '@/stores/admin'

const admin = useAdminStore()
const route = useRoute()

const health = ref<HealthResponse | null>(null)
const healthState = ref<'checking' | 'online' | 'offline'>('checking')
let healthTimer: number | undefined

const pageTitle = computed(() => (typeof route.meta.title === 'string' ? route.meta.title : '控制台'))

const healthText = computed(() => {
  if (healthState.value === 'checking') {
    return '正在检测网关服务状态...'
  }
  if (healthState.value === 'online' && health.value) {
    return `服务运行正常 · ${health.value.name} v${health.value.version}`
  }
  return '无法连接网关，请确认后端服务已启动'
})

const healthClass = computed(() => `is-${healthState.value}`)

async function refreshHealth(): Promise<void> {
  healthState.value = 'checking'
  try {
    health.value = await getHealth()
    healthState.value = 'online'
  } catch {
    health.value = null
    healthState.value = 'offline'
  }
}

onMounted(() => {
  void refreshHealth()
  healthTimer = window.setInterval(() => {
    void refreshHealth()
  }, 45000)
})

onBeforeUnmount(() => {
  if (healthTimer !== undefined) {
    window.clearInterval(healthTimer)
  }
})
</script>

<template>
  <div class="admin-shell">
    <aside class="sidebar">
      <div class="brand">
        <span class="brand-mark" aria-hidden="true">
          <svg viewBox="0 0 32 32" width="22" height="22" fill="none">
            <path
              d="M5 22V10l11 8 11-8v12"
              stroke="currentColor"
              stroke-width="2.6"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
            <circle cx="16" cy="24" r="2" fill="#22d3ee" />
          </svg>
        </span>
        <div class="brand-text">
          <strong>AI Gateway</strong>
          <span>CONSOLE</span>
        </div>
      </div>

      <nav class="nav" aria-label="主导航">
        <p class="nav-label">工作台</p>
        <RouterLink
          to="/"
          class="nav-item"
          active-class=""
          exact-active-class="is-active"
        >
          <el-icon :size="17"><Setting /></el-icon>
          <span>供应商管理</span>
          <span class="nav-badge">M1</span>
        </RouterLink>
        <RouterLink to="/mcp" class="nav-item" active-class="is-active">
          <el-icon :size="17"><Connection /></el-icon>
          <span>MCP 服务</span>
          <span class="nav-badge">MCP</span>
        </RouterLink>
        <RouterLink to="/a2a" class="nav-item" active-class="is-active">
          <el-icon :size="17"><Share /></el-icon>
          <span>A2A 服务</span>
          <span class="nav-badge">A2A</span>
        </RouterLink>
        <p class="nav-label nav-label--group">组织与权限</p>
        <RouterLink to="/organizations" class="nav-item" active-class="is-active">
          <el-icon :size="17"><OfficeBuilding /></el-icon>
          <span>组织管理</span>
        </RouterLink>
        <RouterLink to="/users" class="nav-item" active-class="is-active">
          <el-icon :size="17"><User /></el-icon>
          <span>人员管理</span>
        </RouterLink>
        <RouterLink to="/applications" class="nav-item" active-class="is-active">
          <el-icon :size="17"><Grid /></el-icon>
          <span>应用管理</span>
        </RouterLink>
      </nav>

      <div class="sidebar-spacer" />

      <section class="side-card" aria-live="polite">
        <div class="side-card__head">
          <span class="status-dot" :class="healthClass" />
          <span>网关服务</span>
          <span v-if="health" class="side-card__version">v{{ health.version }}</span>
        </div>
        <p class="side-card__text">{{ healthText }}</p>
        <button
          type="button"
          class="side-refresh"
          :disabled="healthState === 'checking'"
          @click="refreshHealth"
        >
          <el-icon :class="{ 'is-spinning': healthState === 'checking' }"><Refresh /></el-icon>
          重新检测
        </button>
      </section>

      <div class="sidebar-footer">
        <button type="button" class="token-button" @click="admin.openTokenDialog()">
          <span class="token-button__icon"><el-icon :size="16"><Key /></el-icon></span>
          <span class="token-button__text">
            <strong>管理员令牌</strong>
            <small>{{ admin.hasToken ? '已配置 · 点击更换' : '未配置 · 点击设置' }}</small>
          </span>
          <span class="token-state" :class="{ 'is-set': admin.hasToken }" />
        </button>
        <a class="doc-link" href="/api-docs/openapi.json" target="_blank" rel="noopener noreferrer">
          <el-icon :size="15"><Document /></el-icon>
          <span>OpenAPI 文档</span>
        </a>
      </div>
    </aside>

    <div class="content">
      <header class="topbar">
        <div class="topbar__crumbs">
          <span>控制台</span>
          <span class="topbar__sep">/</span>
          <strong>{{ pageTitle }}</strong>
        </div>
        <div class="topbar__right">
          <span class="topbar-chip" :class="{ 'is-warning': !admin.hasToken }">
            <span class="topbar-chip__dot" />
            {{ admin.hasToken ? '管理员会话已配置' : '未配置管理员令牌' }}
          </span>
        </div>
      </header>

      <main class="page">
        <RouterView />
      </main>
    </div>
  </div>
</template>

<style scoped>
.admin-shell {
  display: flex;
  min-height: 100vh;
  background: #f4f6fb;
}

.sidebar {
  position: sticky;
  top: 0;
  display: flex;
  flex-direction: column;
  width: 256px;
  height: 100vh;
  padding: 26px 18px 20px;
  flex-shrink: 0;
  color: #cbd5e1;
  background:
    radial-gradient(120% 60% at 0% 0%, rgba(99, 102, 241, 0.27), transparent 60%),
    radial-gradient(100% 50% at 100% 100%, rgba(34, 211, 238, 0.12), transparent 60%),
    #0b1220;
  overflow-y: auto;
}

.brand {
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 0 8px 26px;
}

.brand-mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 38px;
  height: 38px;
  border-radius: 11px;
  color: #fff;
  background: linear-gradient(135deg, #6366f1, #4338ca);
  box-shadow: 0 8px 20px rgba(79, 70, 229, 0.4);
  flex-shrink: 0;
}

.brand-text {
  display: flex;
  flex-direction: column;
  line-height: 1.15;
}

.brand-text strong {
  font-size: 16px;
  font-weight: 650;
  letter-spacing: 0.01em;
  color: #f8fafc;
}

.brand-text span {
  margin-top: 4px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.22em;
  color: #818cf8;
}

.nav {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.nav-label {
  margin: 0 0 4px;
  padding: 0 10px;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.12em;
  color: #64748b;
}

.nav-label--group {
  margin-top: 14px;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border-radius: 10px;
  color: #94a3b8;
  font-size: 13.5px;
  font-weight: 500;
  text-decoration: none;
  border: 1px solid transparent;
  transition:
    background 0.18s ease,
    color 0.18s ease,
    border-color 0.18s ease;
}

.nav-item:hover {
  color: #e2e8f0;
  background: rgba(148, 163, 184, 0.08);
}

.nav-item.is-active {
  color: #fff;
  background: linear-gradient(135deg, rgba(99, 102, 241, 0.26), rgba(99, 102, 241, 0.12));
  border-color: rgba(129, 140, 248, 0.28);
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.06);
}

.nav-item.is-active :deep(.el-icon) {
  color: #a5b4fc;
}

.nav-badge {
  margin-left: auto;
  padding: 1px 6px;
  border-radius: 5px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.04em;
  color: #a5b4fc;
  background: rgba(99, 102, 241, 0.16);
}

.sidebar-spacer {
  flex: 1;
  min-height: 28px;
}

.side-card {
  padding: 14px;
  margin-bottom: 14px;
  border-radius: 12px;
  border: 1px solid rgba(148, 163, 184, 0.14);
  background: rgba(15, 23, 42, 0.55);
}

.side-card__head {
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12.5px;
  font-weight: 600;
  color: #e2e8f0;
}

.side-card__version {
  margin-left: auto;
  font-size: 10.5px;
  font-weight: 500;
  color: #64748b;
}

.status-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #64748b;
  flex-shrink: 0;
}

.status-dot.is-online {
  background: #34d399;
  box-shadow: 0 0 0 3px rgba(52, 211, 153, 0.16);
}

.status-dot.is-offline {
  background: #f87171;
  box-shadow: 0 0 0 3px rgba(248, 113, 113, 0.16);
}

.status-dot.is-checking {
  background: #fbbf24;
  animation: pulse 1.2s ease-in-out infinite;
}

.side-card__text {
  margin: 8px 0 11px;
  font-size: 11.5px;
  line-height: 1.6;
  color: #94a3b8;
}

.side-refresh {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0;
  border: none;
  background: none;
  font-size: 11.5px;
  font-weight: 500;
  color: #a5b4fc;
  cursor: pointer;
}

.side-refresh:hover:not(:disabled) {
  color: #c7d2fe;
}

.side-refresh:disabled {
  opacity: 0.65;
  cursor: default;
}

.side-refresh .is-spinning {
  animation: spin 0.9s linear infinite;
}

.sidebar-footer {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 14px;
  border-top: 1px solid rgba(148, 163, 184, 0.12);
}

.token-button {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 8px 9px;
  border: 1px solid transparent;
  border-radius: 10px;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
  transition: background 0.18s ease;
}

.token-button:hover {
  background: rgba(148, 163, 184, 0.09);
}

.token-button__icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  border-radius: 8px;
  color: #a5b4fc;
  background: rgba(99, 102, 241, 0.15);
  flex-shrink: 0;
}

.token-button__text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.3;
}

.token-button__text strong {
  font-size: 12.5px;
  font-weight: 550;
  color: #e2e8f0;
}

.token-button__text small {
  margin-top: 2px;
  font-size: 11px;
  color: #64748b;
}

.token-state {
  width: 6px;
  height: 6px;
  margin-left: auto;
  border-radius: 50%;
  background: #fbbf24;
  flex-shrink: 0;
}

.token-state.is-set {
  background: #34d399;
}

.doc-link {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 7px 10px;
  border-radius: 8px;
  font-size: 12px;
  color: #64748b;
  text-decoration: none;
  transition:
    color 0.18s ease,
    background 0.18s ease;
}

.doc-link:hover {
  color: #cbd5e1;
  background: rgba(148, 163, 184, 0.08);
}

.content {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
}

.topbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  height: 62px;
  padding: 0 34px;
  background: rgba(255, 255, 255, 0.82);
  border-bottom: 1px solid #e6ebf2;
  backdrop-filter: blur(10px);
  position: sticky;
  top: 0;
  z-index: 20;
}

.topbar__crumbs {
  display: flex;
  align-items: center;
  gap: 9px;
  font-size: 13px;
  color: #94a3b8;
}

.topbar__crumbs strong {
  font-weight: 600;
  color: #0f172a;
}

.topbar__sep {
  color: #cbd5e1;
}

.topbar-chip {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 5px 11px;
  border-radius: 999px;
  border: 1px solid #d1fae5;
  background: #ecfdf5;
  font-size: 11.5px;
  font-weight: 500;
  color: #047857;
  white-space: nowrap;
}

.topbar-chip__dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #10b981;
}

.topbar-chip.is-warning {
  border-color: #fde68a;
  background: #fffbeb;
  color: #b45309;
}

.topbar-chip.is-warning .topbar-chip__dot {
  background: #f59e0b;
}

.page {
  flex: 1;
  width: 100%;
  max-width: 1460px;
  margin: 0 auto;
  padding: 30px 34px 44px;
}

@keyframes pulse {
  0%,
  100% {
    opacity: 1;
  }
  50% {
    opacity: 0.4;
  }
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 900px) {
  .admin-shell {
    flex-direction: column;
  }

  .sidebar {
    position: static;
    flex-direction: row;
    align-items: center;
    gap: 12px;
    width: 100%;
    height: auto;
    padding: 13px 18px;
    overflow: visible;
  }

  .brand {
    padding: 0;
  }

  .brand-mark {
    width: 34px;
    height: 34px;
    border-radius: 10px;
  }

  .nav,
  .sidebar-spacer,
  .side-card,
  .doc-link {
    display: none;
  }

  .sidebar-footer {
    flex-direction: row;
    margin-left: auto;
    padding-top: 0;
    border-top: none;
  }

  .token-button {
    padding: 6px 8px;
  }

  .token-button__text small {
    display: none;
  }

  .topbar {
    display: none;
  }

  .page {
    padding: 22px 18px 36px;
  }
}

@media (max-width: 520px) {
  .token-button__text {
    display: none;
  }
}
</style>
