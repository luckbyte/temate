import { createApp } from "vue";
import App from "./App.vue";
import router from "./router/routes.ts";
import 'virtual:uno.css'
import '@unocss/reset/tailwind.css'
import 'vant/lib/index.css';


const app = createApp(App)
app.use(router)

app.mount('#app')
