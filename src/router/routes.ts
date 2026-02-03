import { createRouter, createWebHistory } from 'vue-router'
import { check_grafana_config } from '../api/config'

const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  routes: [
    {
      path: '/',
      name: 'home',
      component: () => import('../views/HomeView.vue'),
    },
    {
        path: '/setting',
        name: 'setting',
        component: () => import('../views/SettingView.vue'),
    },
    {
        path: '/dashcam',
        name: 'dashcam',
        component: () => import('../views/DashcamView.vue'),
    },
  ],
})

router.beforeEach(async (to, _from, next) => {
  if (to.name === 'dashcam') {
    next()
    return
  }

  try {
    const hasConfig = await check_grafana_config()
    if (!hasConfig) {
      next({ name: 'setting', query: { from: 'init' } })
    } else {
      next()
    }
  } catch (error) {
    console.error('Failed to check config:', error)
    // If check fails, we might assume config is missing or broken
    next({ name: 'setting' })
  }
})

export default router
