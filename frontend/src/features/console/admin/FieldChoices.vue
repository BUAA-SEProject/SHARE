<script setup lang="ts">
import { newChoice, type ChoiceInput } from './admin-editors'
import { uuidPattern } from './admin-data'
import InfoTip from '../../../shared/ui/InfoTip.vue'

const choices = defineModel<ChoiceInput[]>({ required: true })
</script>

<template>
  <fieldset class="min-w-0">
    <legend class="inline-flex items-center gap-1.5">
      <span>冲突字段取值</span>
      <InfoTip text="无冲突时留空。有冲突时，为每个字段选择来源版本或填写有证据的人工值。" />
    </legend>
    <div class="console-form pt-1">
    <div v-for="(entry, index) in choices" :key="index" class="console-form border-t border-hairline pt-3 first:border-t-0 first:pt-0">
      <div class="console-grid">
        <label>字段名<input v-model.trim="entry.field" class="field-input" required maxlength="100"></label>
        <label>依据方式<select v-model="entry.kind" class="field-select"><option value="source">采用来源</option><option value="manual">人工值</option></select></label>
      </div>
      <div v-if="entry.kind === 'source'" class="console-grid">
        <label>来源记录 ID<input v-model.trim="entry.sourceId" class="field-input font-mono text-[12px]" required :pattern="uuidPattern"></label>
        <label>来源版本<input v-model.number="entry.version" class="field-input tabular-nums" type="number" min="1" required></label>
      </div>
      <div v-else class="console-grid console-grid--3">
        <label>人工值（JSON）<input v-model.trim="entry.value" class="field-input font-mono text-[12px]" required></label>
        <label>证据 HTTPS 链接<input v-model.trim="entry.evidenceUrl" class="field-input" type="url" pattern="https://.+" maxlength="2048" required></label>
        <label>证据说明<input v-model.trim="entry.evidenceNote" class="field-input" maxlength="1000" required></label>
      </div>
      <div><button type="button" class="btn-secondary btn-sm" @click="choices.splice(index, 1)">移除字段</button></div>
    </div>
    <div v-if="choices.length < 100"><button type="button" class="btn-secondary btn-sm" @click="choices.push(newChoice())">添加冲突字段</button></div>
    </div>
  </fieldset>
</template>
