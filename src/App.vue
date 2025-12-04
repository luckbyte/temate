<script setup lang="ts">
import { ref } from "vue";
import { load_grafana_config, save_grafana_config } from "./api/api";

const config = ref();
const url = ref("http://114.55.35.38:3000")
const apiKey = ref("glsa_WJT9w6pJ5qKgjuYOW4kOxo9I86vtNG9L_2213c969");

async function load_grafana_configs() {
  config.value = await load_grafana_config();
  console.log(config.value);
}

</script>

<template>
  <van-config-provider theme="dark">
    <main class="container">
    
    <form class="row" @submit.prevent="save_grafana_config(url, apiKey)">
      <van-button type="primary">保存配置</van-button>
    </form>
    
    <form class="row" @submit.prevent="load_grafana_configs">
      <van-button type="primary">加载配置</van-button>
    </form>
    <p>{{ config }}</p>
  </main>
  </van-config-provider>
</template>

<style>
.van-theme-dark body {
  color: #f5f5f5;
  background-color: black;
}

</style>