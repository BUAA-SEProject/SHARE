<script setup lang="ts">
defineProps<{ materials: Record<string, unknown>[] }>()
function httpsLink(value: unknown): string | undefined {
  if (typeof value !== 'string') return undefined
  try {
    const url = new URL(value)
    if (url.protocol === 'https:' && !url.username && !url.password) return url.href
  } catch {
    return undefined
  }
}
</script>

<template>
  <section v-if="materials.length">
    <h3>材料与证据</h3>
    <ul>
      <li v-for="(material, index) in materials" :key="index">
        <a v-if="httpsLink(material.url)" :href="httpsLink(material.url)" target="_blank" rel="noopener noreferrer">{{ material.url }}</a>
        <span v-else-if="material.source_record_id">来源记录 {{ material.source_record_id }} · 版本 {{ material.source_version }}</span>
        <span v-else>{{ material.kind ?? '公开材料' }}</span>
        <p v-if="material.explanation">{{ material.explanation }}</p>
      </li>
    </ul>
  </section>
</template>
