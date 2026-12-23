<script setup lang="ts">
// 主界面底部的传输面板：与主界面同层，不遮挡终端；可拖动上边缘调整高度。
import { ArrowDownUp, Pause, Play, Trash2, X } from "@lucide/vue";
import { computed, onBeforeUnmount, ref } from "vue";
import TransferItem from "@/features/transfer/TransferItem.vue";
import { transfersPanel } from "@/features/transfer/transfersPanel";
import { summarizeTransfers } from "@/features/transfer/transfer";
import { api, errorMessage } from "@/shared/api";
import { t } from "@/shared/i18n";
import { message } from "@/shared/ui";
import IconButton from "@/shared/ui-kit/IconButton.vue";
import UiButton from "@/shared/ui-kit/UiButton.vue";
import { formatSize } from "@/shared/util";
import { useApp } from "@/shared/store";
import { accentText, dim, fg, glassBar, line, lineFill } from "@/shared/ui-kit/styles";

const app = useApp();
const summary = computed(() => summarizeTransfers(app.transfers));
/** 新任务在前。 */
const active = computed(() => [...summary.value.active].reverse());
const finished = computed(() => [...summary.value.finished].reverse());
/** 分区列表，新任务在前。 */
const sections = computed(() =>
  [
    { key: "active", label: t("transfer.sectionActive"), items: active.value },
    { key: "finished", label: t("transfer.sectionFinished"), items: finished.value },
  ].filter((section) => section.items.length),
);
/** 有正在传输（可暂停）的任务。 */
const pausable = computed(() => summary.value.active.some((item) => item.state === "running"));

const detail = computed(() => {
  const parts: string[] = [];
  if (summary.value.active.length) {
    parts.push(t("transfer.active", { count: summary.value.active.length }));
    parts.push(summary.value.flowing ? `${formatSize(summary.value.speed)}/s` : t("transfer.paused"));
  }
  if (summary.value.finished.length) parts.push(t("transfer.finished", { count: summary.value.finished.length }));
  return parts.join(" · ");
});

function act(run: Promise<void>) {
  run.catch((e) => message.error(errorMessage(e)));
}

function pauseAll() {
  for (const item of summary.value.active) {
    if (item.state === "running") act(api.transferControl(item.id, "pause"));
  }
}

function resumeAll() {
  for (const item of summary.value.active) {
    if (item.state === "paused") act(api.transferControl(item.id, "resume"));
  }
}

function clear() {
  act(app.clearTransfers());
}

/** 面板高度，默认 256px，可拖动上边缘在 140px 到 70% 窗口高度之间调整。 */
const height = ref(256);
let stopDrag: (() => void) | undefined;
function startDrag(event: MouseEvent) {
  event.preventDefault();
  const startY = event.clientY;
  const startHeight = height.value;
  const move = (ev: MouseEvent) => {
    const next = startHeight + (startY - ev.clientY);
    height.value = Math.min(Math.max(next, 140), Math.max(140, window.innerHeight * 0.7));
  };
  stopDrag = () => {
    window.removeEventListener("mousemove", move);
    window.removeEventListener("mouseup", stopDrag!);
    stopDrag = undefined;
  };
  window.addEventListener("mousemove", move);
  window.addEventListener("mouseup", stopDrag);
}
onBeforeUnmount(() => stopDrag?.());
</script>

<template>
  <section :class="[glassBar, fg, 'relative flex shrink-0 flex-col']" :style="{ height: `${height}px` }">
    <!-- 拖动调整高度。 -->
    <div :class="[line, 'group relative h-1 shrink-0 cursor-row-resize border-t']" @mousedown="startDrag">
      <span class="absolute top-0 left-1/2 h-1 w-10 -translate-x-1/2 rounded-full bg-transparent transition-colors group-hover:bg-blue-500/60" />
    </div>

    <header class="flex h-11 shrink-0 items-center gap-2 px-4">
      <span :class="[accentText, 'grid size-7 shrink-0 place-items-center rounded-lg bg-blue-500/12']"><ArrowDownUp :size="15" /></span>
      <span class="shrink-0 text-sm font-semibold">{{ t("transfer.title") }}</span>
      <span v-if="detail" :class="[dim, 'min-w-0 truncate text-xs tabular-nums']">{{ detail }}</span>
      <div class="ml-auto flex shrink-0 items-center gap-0.5">
        <UiButton v-if="pausable" ghost size="tiny" @click="pauseAll">
          <template #icon><Pause :size="12" /></template>{{ t("transfer.pauseAll") }}
        </UiButton>
        <UiButton v-if="summary.paused" ghost size="tiny" @click="resumeAll">
          <template #icon><Play :size="12" /></template>{{ t("transfer.resumeAll") }}
        </UiButton>
        <UiButton ghost size="tiny" :disabled="!finished.length" @click="clear">
          <template #icon><Trash2 :size="12" /></template>{{ t("transfer.clear") }}
        </UiButton>
        <i :class="[lineFill, 'mx-1.5 h-4 w-px shrink-0']" />
        <IconButton size="tiny" :title="t('transfer.hide')" @click="transfersPanel.open = false"><X :size="14" /></IconButton>
      </div>
    </header>

    <div v-if="!app.transfers.length" :class="[dim, 'flex min-h-0 flex-1 flex-col items-center justify-center gap-1.5 px-6 text-center']">
      <span class="grid size-9 place-items-center rounded-xl bg-zinc-900/5 dark:bg-white/5"><ArrowDownUp :size="17" /></span>
      <span class="text-sm font-medium">{{ t("transfer.empty") }}</span>
      <span class="text-xs">{{ t("transfer.emptyHint") }}</span>
    </div>
    <div v-else class="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-4 pb-4">
      <section v-for="section in sections" :key="section.key" class="flex flex-col gap-2">
        <div :class="[dim, 'px-0.5 text-xs font-semibold']">{{ section.label }} · {{ section.items.length }}</div>
        <div class="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-2.5">
          <TransferItem v-for="item in section.items" :key="item.id" :item="item" />
        </div>
      </section>
    </div>
  </section>
</template>
