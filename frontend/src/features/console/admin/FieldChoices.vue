<script setup lang="ts">
import { newChoice, type ChoiceInput } from './admin-editors'
import { uuidPattern } from './admin-data'

const choices = defineModel<ChoiceInput[]>({ required: true })
</script>

<template>
  <fieldset class="console-form">
    <legend>冲突字段取值</legend>
    <p class="console-muted">无冲突时留空。有冲突时，为每个字段选择来源版本或填写有证据的人工值。</p>
    <div v-for="(entry, index) in choices" :key="index" class="console-form">
      <div class="console-grid">
        <label>字段名<input v-model.trim="entry.field" required maxlength="100"></label>
        <label>依据方式<select v-model="entry.kind"><option value="source">采用来源</option><option value="manual">人工值</option></select></label>
        <template v-if="entry.kind === 'source'">
          <label>来源记录 ID<input v-model.trim="entry.sourceId" required :pattern="uuidPattern"></label>
          <label>来源版本<input v-model.number="entry.version" type="number" min="1" required></label>
        </template>
        <template v-else>
          <label>人工值（JSON）<input v-model.trim="entry.value" required></label>
          <label>证据 HTTPS 链接<input v-model.trim="entry.evidenceUrl" type="url" pattern="https://.+" maxlength="2048" required></label>
          <label>证据说明<input v-model.trim="entry.evidenceNote" maxlength="1000" required></label>
        </template>
      </div>
      <div><button type="button" class="console-secondary" @click="choices.splice(index, 1)">移除字段</button></div>
    </div>
    <div v-if="choices.length < 100"><button type="button" class="console-secondary" @click="choices.push(newChoice())">添加冲突字段</button></div>
  </fieldset>
</template>
