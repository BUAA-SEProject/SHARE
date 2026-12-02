<script setup lang="ts">
import { newPatch, type PatchInput } from './admin-editors'

defineProps<{ target: 'achievement' | 'scholar' }>()
const fields = defineModel<PatchInput[]>({ required: true })
</script>

<template>
  <fieldset class="console-form">
    <legend>字段补丁</legend>
    <p class="console-muted">值使用 JSON 格式。字符串用英文双引号，空值填 null，多个关键词或别名填 JSON 数组。</p>
    <div v-for="(field, index) in fields" :key="index" class="console-form">
      <label v-if="target === 'scholar'">字段
        <select v-model="field.field" required>
          <option value="" disabled>选择学者字段</option><option value="name">姓名</option>
          <option value="aliases">别名</option><option value="biography">简介</option>
        </select>
      </label>
      <label v-else>成果字段
        <input v-model.trim="field.field" required maxlength="100" pattern="title|statistical_year|keywords|type_details\.[A-Za-z_]+">
        <small>使用 title、statistical_year、keywords 或 type_details 下允许更正的非身份字段。</small>
      </label>
      <div class="console-grid">
        <label>当前值<textarea v-model.trim="field.current" required rows="2"></textarea></label>
        <label>建议值<textarea v-model.trim="field.proposed" required rows="2"></textarea></label>
        <label>证据链接<input v-model.trim="field.evidenceUrl" type="url" pattern="https://.+" maxlength="2048" required></label>
        <label>证据说明<input v-model.trim="field.evidenceNote" maxlength="1000" required></label>
      </div>
      <div v-if="fields.length > 1"><button type="button" class="console-secondary" @click="fields.splice(index, 1)">移除此字段</button></div>
    </div>
    <div v-if="fields.length < 30"><button type="button" class="console-secondary" @click="fields.push(newPatch())">添加字段</button></div>
  </fieldset>
</template>
