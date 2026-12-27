import { createApp } from 'vue'
import { createPinia } from 'pinia'
import ElementPlus from 'element-plus'
import zhCn from 'element-plus/es/locale/lang/zh-cn'
import 'element-plus/dist/index.css'

import './styles/main.css'
import './styles/directory.css'
import App from './App.vue'
import router from './router'
import { setUnauthorizedHandler } from './api/client'
import { useAdminStore } from './stores/admin'

const app = createApp(App)
const pinia = createPinia()

app.use(pinia)
app.use(router)
app.use(ElementPlus, { locale: zhCn })

// API 401 responses open the admin token dialog. The token is read from
// localStorage by the Axios request interceptor on every request.
const adminStore = useAdminStore(pinia)
setUnauthorizedHandler(() => adminStore.handleUnauthorized())

app.mount('#app')
