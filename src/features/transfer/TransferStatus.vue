<script setup lang="ts">
import { ArrowDownUp, Pause } from "@lucide/vue";
import { computed } from "vue";
import TransferTicker from "@/features/transfer/TransferTicker.vue";
import { toggleTransfersPanel, transfersPanel } from "@/features/transfer/transfersPanel";
import { summarizeTransfers } from "@/features/transfer/transfer";
import { t } from "@/shared/i18n";
import { formatSize } from "@/shared/util";
import { useApp } from "@/shared/store";
import { dim, hoverFill } from "@/shared/ui-kit/styles";

const app = useApp();
const summary = computed(() => summarizeTransfers(app.transfers));
/** running：有任务在传输；paused：未结束的任务全部暂停；idle：没有未结束的任务。 */
const mode = computed(() => (summary.value.flowing ? "running" : summary.value.active.length ? "paused" : "idle"));
/** 详细数字只放在悬停提示里，状态栏只显示计数或暂停图标。 */
const tip = computed(() => {
  const parts = [t("transfer.title")];
  if (summary.value.active.length) {
    parts.push(t("transfer.active", { count: summary.value.active.length }));
    parts.push(mode.value === "running" ? `${formatSize(summary.value.speed)}/s` : t("transfer.paused"));
  }
  return parts.join(" · ");
});
</script>

<template>
  <button
    type="button"
    :class="[
      hoverFill,
      'flex h-full shrink-0 cursor-pointer items-center gap-2 border-0 bg-transparent px-3 text-current outline-none focus-visible:ring-2 focus-visible:ring-blue-500/60 focus-visible:ring-inset',
      transfersPanel.open && 'bg-zinc-900/6 dark:bg-white/10',
    ]"
    :title="tip"
    :aria-expanded="transfersPanel.open"
    @click="toggleTransfersPanel"
  >
    <TransferTicker v-if="mode === 'running'" :count="summary.active.length" />
    <Pause v-else-if="mode === 'paused'" :size="13" :class="[dim, 'shrink-0']" />
    <ArrowDownUp v-else :size="13" class="shrink-0" />
    <span>{{ t("transfer.title") }}</span>
    <span v-if="mode === 'paused'" :class="[dim, 'tabular-nums']">{{ summary.active.length }}</span>
  </button>
</template>
