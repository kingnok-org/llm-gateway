import { createRouter, createWebHistory } from 'vue-router'

import AdminLayout from '@/layouts/AdminLayout.vue'
import A2aView from '@/views/A2aView.vue'
import ApplicationsView from '@/views/ApplicationsView.vue'
import McpView from '@/views/McpView.vue'
import OrganizationsView from '@/views/OrganizationsView.vue'
import ProvidersView from '@/views/ProvidersView.vue'
import UsersView from '@/views/UsersView.vue'

const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  routes: [
    {
      path: '/',
      component: AdminLayout,
      children: [
        {
          path: '',
          name: 'providers',
          component: ProvidersView,
          meta: { title: '供应商管理' },
        },
        {
          path: 'mcp',
          name: 'mcp',
          component: McpView,
          meta: { title: 'MCP 服务' },
        },
        {
          path: 'a2a',
          name: 'a2a',
          component: A2aView,
          meta: { title: 'A2A 服务' },
        },
        {
          path: 'organizations',
          name: 'organizations',
          component: OrganizationsView,
          meta: { title: '组织管理' },
        },
        {
          path: 'users',
          name: 'users',
          component: UsersView,
          meta: { title: '人员管理' },
        },
        {
          path: 'applications',
          name: 'applications',
          component: ApplicationsView,
          meta: { title: '应用管理' },
        },
      ],
    },
    {
      path: '/:pathMatch(.*)*',
      redirect: '/',
    },
  ],
  scrollBehavior: () => ({ top: 0 }),
})

router.afterEach((to) => {
  const title = typeof to.meta.title === 'string' ? to.meta.title : ''
  document.title = title ? `${title} · AI Gateway` : 'AI Gateway 控制台'
})

export default router
