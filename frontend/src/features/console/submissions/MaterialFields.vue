<script setup lang="ts">
import { emptyMaterial, httpsPattern, type Material } from './records'

const materials = defineModel<Material[]>({ required: true })
</script>

<template>
  <fieldset class="min-w-0">
    <legend>公开证明材料（1–5 条）</legend>
    <div class="console-stack pt-1">
    <div v-for="(material, index) in materials" :key="index" class="material console-stack">
      <div class="console-grid">
        <label>
          材料 {{ index + 1 }} 类型
          <select v-model="material.kind" class="field-select">
            <option value="other_public">其他公开材料</option>
            <option value="institution_page">机构公开页面</option>
            <option value="achievement">成果记录</option>
          </select>
        </label>
        <label>
          公开 HTTPS 链接
          <input v-model.trim="material.url" class="field-input" type="url" required :pattern="httpsPattern" maxlength="2048" placeholder="https://…" />
        </label>
      </div>
      <label>
        材料说明
        <textarea v-model.trim="material.explanation" class="field-textarea" required rows="2" maxlength="1000" />
      </label>
      <div v-if="materials.length > 1">
        <button type="button" class="btn-secondary btn-sm" @click="materials.splice(index, 1)">删除材料 {{ index + 1 }}</button>
      </div>
    </div>
    <div v-if="materials.length < 5">
      <button type="button" class="btn-secondary btn-sm" @click="materials.push(emptyMaterial())">添加材料</button>
    </div>
    </div>
  </fieldset>
</template>

<style scoped>
.material + .material {
  border-top: 1px solid #e3e8ef;
  padding-top: 0.875rem;
}
</style>
