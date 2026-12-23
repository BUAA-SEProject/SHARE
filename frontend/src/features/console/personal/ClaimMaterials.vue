<script setup lang="ts">
import { emptyMaterial, type Material } from './claims'
import InfoTip from '../../../shared/ui/InfoTip.vue'

const materials = defineModel<Material[]>({ required: true })
</script>

<template>
  <fieldset class="min-w-0">
    <legend class="inline-flex items-center gap-1.5">
      <span>公开关联材料</span>
      <InfoTip text="添加 1 至 5 条公开 HTTPS 链接，并说明每条资料与你和该学者门户的关系。" />
    </legend>
    <div class="console-stack pt-1">
    <div v-for="(material, index) in materials" :key="index" class="console-stack border-t border-hairline pt-3 first:border-t-0 first:pt-0">
      <div class="console-grid">
        <label>
          材料 {{ index + 1 }} 的类型
          <select v-model="material.kind" class="field-select">
            <option value="institution_page">机构公开页面</option>
            <option value="achievement">公开科研成果</option>
            <option value="other_public">其他公开资料</option>
          </select>
        </label>
        <label>
          公开链接
          <input v-model.trim="material.url" class="field-input" type="url" maxlength="2048" required placeholder="https://…" />
        </label>
      </div>
      <label>
        关系说明
        <textarea v-model.trim="material.explanation" class="field-textarea" rows="2" maxlength="1000" required />
      </label>
      <div v-if="materials.length > 1" class="console-actions">
        <button type="button" class="btn-secondary btn-sm" @click="materials.splice(index, 1)">删除第 {{ index + 1 }} 条</button>
      </div>
    </div>
    <div v-if="materials.length < 5" class="console-actions">
      <button type="button" class="btn-secondary btn-sm" @click="materials.push(emptyMaterial())">添加材料</button>
    </div>
    </div>
  </fieldset>
</template>
