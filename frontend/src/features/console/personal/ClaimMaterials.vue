<script setup lang="ts">
import { emptyMaterial, type Material } from './claims'

const materials = defineModel<Material[]>({ required: true })
</script>

<template>
  <fieldset>
    <legend>公开关联材料</legend>
    <p class="console-muted">添加 1 至 5 条公开 HTTPS 链接，并说明每条资料与你和该学者门户的关系。</p>
    <div v-for="(material, index) in materials" :key="index" class="console-card console-stack">
      <div class="console-grid">
        <label>
          材料 {{ index + 1 }} 的类型
          <select v-model="material.kind">
            <option value="institution_page">机构公开页面</option>
            <option value="achievement">公开科研成果</option>
            <option value="other_public">其他公开资料</option>
          </select>
        </label>
        <label>
          公开链接
          <input v-model.trim="material.url" type="url" maxlength="2048" required placeholder="https://…" />
        </label>
      </div>
      <label>
        关系说明
        <textarea v-model.trim="material.explanation" rows="2" maxlength="1000" required />
      </label>
      <div v-if="materials.length > 1" class="console-actions">
        <button type="button" class="console-secondary" @click="materials.splice(index, 1)">删除第 {{ index + 1 }} 条</button>
      </div>
    </div>
    <div v-if="materials.length < 5" class="console-actions">
      <button type="button" class="console-secondary" @click="materials.push(emptyMaterial())">添加材料</button>
    </div>
  </fieldset>
</template>

<style scoped>
fieldset { display: grid; gap: 0.75rem; border: 0; margin: 0; padding: 0; min-inline-size: 0; }
legend { font-weight: 650; padding: 0; }
</style>
