<script setup lang="ts">
import { newPatch, type PatchInput } from './admin-editors'
import InfoTip from '../../../shared/ui/InfoTip.vue'

defineProps<{ target: 'achievement' | 'scholar' }>()
const fields = defineModel<PatchInput[]>({ required: true })
</script>

<template>
  <fieldset class="min-w-0">
    <legend class="inline-flex items-center gap-1.5">
      <span>字段补丁</span>
      <InfoTip text="值使用 JSON 格式。字符串用英文双引号，空值填 null，多个关键词或别名填 JSON 数组。" />
    </legend>
    <div class="console-form pt-1">
    <div v-for="(field, index) in fields" :key="index" class="console-form border-t border-hairline pt-3 first:border-t-0 first:pt-0">
      <div class="console-grid">
        <label v-if="target === 'scholar'">字段
          <select v-model="field.field" class="field-select" required>
            <option value="" disabled>选择学者字段</option><option value="name">姓名</option>
            <option value="aliases">别名</option><option value="biography">简介</option>
          </select>
        </label>
        <label v-else>
          <span class="inline-flex items-center gap-1">
            <span>成果字段</span>
            <InfoTip text="使用 title、statistical_year、keywords 或 type_details 下允许更正的非身份字段。" />
          </span>
          <input v-model.trim="field.field" class="field-input font-mono text-[12px]" required maxlength="100" pattern="title|statistical_year|keywords|type_details\.[A-Za-z_]+" placeholder="title / statistical_year / keywords / type_details.*">
        </label>
      </div>
      <div class="console-grid">
        <label>当前值<textarea v-model.trim="field.current" class="field-textarea font-mono text-[12px]" required rows="2"></textarea></label>
        <label>建议值<textarea v-model.trim="field.proposed" class="field-textarea font-mono text-[12px]" required rows="2"></textarea></label>
      </div>
      <div class="console-grid">
        <label>证据链接<input v-model.trim="field.evidenceUrl" class="field-input" type="url" pattern="https://.+" maxlength="2048" required placeholder="https://…"></label>
        <label>证据说明<input v-model.trim="field.evidenceNote" class="field-input" maxlength="1000" required></label>
      </div>
      <div v-if="fields.length > 1"><button type="button" class="btn-secondary btn-sm" @click="fields.splice(index, 1)">移除此字段</button></div>
    </div>
    <div v-if="fields.length < 30"><button type="button" class="btn-secondary btn-sm" @click="fields.push(newPatch())">添加字段</button></div>
    </div>
  </fieldset>
</template>
