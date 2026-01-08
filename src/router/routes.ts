import { createRouter, createWebHistory } from 'vue-router'

const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  routes: [
    {
        path: '/setting',
        name: 'setting',
        component: () => import('../views/setting/SettingView.vue'),
      },
    {
      path: '/',
      name: 'home',
      component: () => import('../views/home/HomeView.vue'),
    },
  ],
})

export default router
