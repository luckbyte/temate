import { createRouter, createWebHistory } from 'vue-router'
import { check_grafana_config } from '../api/config'

const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  scrollBehavior(to) {
    if (to.name === 'trip-statistics' || to.name === 'charge-details' || to.name === 'tire-pressure' || to.name === 'usb-connect') return { top: 0 }
  },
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
        path: '/usb-connect',
        name: 'usb-connect',
        component: () => import('../views/UsbConnectView.vue'),
    },
    {
        path: '/dashcam',
        name: 'dashcam',
        component: () => import('../views/DashcamView.vue'),
    },
    {
        path: '/trip-report',
        name: 'trip-report',
        component: () => import('../views/TripReportView.vue'),
    },
    {
        path: '/trip-record',
        name: 'trip-record',
        component: () => import('../views/TripRecordView.vue'),
    },
    {
        path: '/trip-record/:id',
        name: 'trip-statistics',
        component: () => import('../views/TripStatisticsView.vue'),
    },
    {
        path: '/charge-record',
        name: 'charge-record',
        component: () => import('../views/ChargeRecordView.vue'),
    },
    {
        path: '/charge-record/:id',
        name: 'charge-details',
        component: () => import('../views/ChargeDetailsView.vue'),
    },
    {
        path: '/park-record',
        name: 'park-record',
        component: () => import('../views/ParkRecordView.vue'),
    },
    {
        path: '/tire-pressure',
        name: 'tire-pressure',
        component: () => import('../views/TirePressureView.vue'),
    },
  ],
})

router.beforeEach(async (to, _from, next) => {
  if (to.name === 'setting') {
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
