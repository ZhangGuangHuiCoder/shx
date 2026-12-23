<script setup lang="ts">
// 单个传输任务卡片：状态、进度与操作。
import { ArrowDown, ArrowUp, FolderOpen, Pause, Play, RotateCw, TriangleAlert, X } from "@lucide/vue";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { computed } from "vue";
import { api, errorMessage, type Transfer, type TransferState } from "@/shared/api";
import IconButton from "@/shared/ui-kit/IconButton.vue";
import { t } from "@/shared/i18n";
import { message } from "@/shared/ui";
import { formatDuration, formatSize } from "@/shared/util";
import { isActive } from "@/features/transfer/transfer";
import { accentText, dangerText, dim, line, lineFill, okText, warnText } from "@/shared/ui-kit/styles";

const props = defineProps<{ item: Transfer }>();

/** 各状态的图标底色、文字与进度条颜色。 */
const TONE: Record<TransferState, { box: string; text: string; bar: string }> = {
  queued: { box: "bg-blue-500/12 text-blue-500", text: dim, bar: "bg-blue-400/60" },
  packing: { box: "bg-blue-500/12 text-blue-500", text: accentText, bar: "bg-blue-400/60" },
  running: { box: "bg-blue-500/12 text-blue-500", text: accentText, bar: "bg-linear-to-r from-blue-400 to-blue-500" },
  paused: { box: "bg-amber-500/15 text-amber-600 dark:text-amber-400", text: warnText, bar: "bg-amber-500/80" },
  done: { box: "bg-emerald-500/15 text-emerald-600 dark:text-emerald-400", text: okText, bar: "bg-emerald-500" },
  failed: { box: "bg-red-500/15 text-red-500", text: dangerText, bar: "bg-red-500/70" },
  cancelled: { box: "bg-zinc-500/15 text-zinc-500 dark:text-zinc-400", text: dim, bar: "bg-zinc-400" },
};

const tone = computed(() => TONE[props.item.state]);

function percent(item: Transfer): number {
  if (item.state === "done") return 100;
  return item.total ? Math.min(100, Math.round((item.transferred / item.total) * 100)) : 0;
}

function showPercent(item: Transfer): boolean {
  if (item.state === "packing" || item.state === "failed") return false;
  return item.state === "done" || item.total > 0;
}

function meta(item: Transfer): string {
  // 打包完成前无法得知大小。
  if (item.state === "packing") return t("transfer.packingDetail");
  const parts = [`${formatSize(item.transferred)} / ${formatSize(item.total)}`];
  if (item.filesTotal > 1) parts.push(t("transfer.files", { done: item.filesDone, total: item.filesTotal }));
  if (item.state === "running") {
    parts.push(`${formatSize(item.speed)}/s`);
    if (item.speed > 0 && item.total > item.transferred) {
      parts.push(t("transfer.remaining", { time: formatDuration((item.total - item.transferred) / item.speed) }));
    }
  }
  if (item.current && item.filesTotal > 1) parts.push(item.current);
  return parts.join(" · ");
}

function act(run: Promise<void>) {
  run.catch((e) => message.error(errorMessage(e)));
}

/** 在系统文件管理器中显示（文件可能已被移走）。 */
function reveal(path: string) {
  revealItemInDir(path).catch(() => message.error(t("transfer.revealFailed", { path })));
}
</script>

<template>
  <div :class="[line, 'flex min-w-0 flex-col gap-2 rounded-xl border bg-white/60 p-3 shadow-xs dark:bg-white/5']">
    <div class="flex items-start gap-2.5">
      <span :class="[tone.box, 'grid size-7 shrink-0 place-items-center rounded-lg']">
        <component :is="item.direction === 'upload' ? ArrowUp : ArrowDown" :size="14" :stroke-width="2" />
      </span>
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-2">
          <span class="min-w-0 flex-1 truncate text-sm font-medium" :title="item.name">{{ item.name }}</span>
          <span :class="[tone.text, 'shrink-0 text-xs']">{{ t(`transfer.${item.state}`) }}</span>
        </div>
        <div :class="[dim, 'truncate text-xs']" :title="`${item.source} → ${item.destDir}`">→ {{ item.destDir }}</div>
      </div>
      <div class="-mt-0.5 -mr-1 flex shrink-0 items-center gap-0.5">
        <IconButton v-if="item.local && item.state === 'done'" size="tiny" :title="t('transfer.reveal')" @click="reveal(item.local)">
          <FolderOpen :size="13" />
        </IconButton>
        <IconButton v-if="item.state === 'running'" size="tiny" :title="t('transfer.pause')" @click="act(api.transferControl(item.id, 'pause'))">
          <Pause :size="13" />
        </IconButton>
        <IconButton v-if="item.state === 'paused'" size="tiny" :title="t('transfer.resume')" @click="act(api.transferControl(item.id, 'resume'))">
          <Play :size="13" />
        </IconButton>
        <IconButton v-if="item.state === 'failed' || item.state === 'cancelled'" size="tiny" :title="t('transfer.retry')" @click="act(api.transferRetry(item.id))">
          <RotateCw :size="13" />
        </IconButton>
        <IconButton v-if="isActive(item)" size="tiny" :title="t('common.cancel')" @click="act(api.transferControl(item.id, 'cancel'))">
          <X :size="13" />
        </IconButton>
      </div>
    </div>

    <!-- 进度不可度量时闪烁。 -->
    <div :class="[lineFill, 'h-1.5 overflow-hidden rounded-full']">
      <div
        :class="[tone.bar, 'h-full rounded-full', item.state === 'packing' ? 'motion-safe:animate-pulse' : 'transition-all duration-200 ease-linear']"
        :style="{ width: item.state === 'packing' ? '100%' : `${percent(item)}%` }"
      />
    </div>

    <div class="flex items-center gap-2 text-xs">
      <template v-if="item.state === 'failed'">
        <TriangleAlert :size="12" :class="[dangerText, 'shrink-0']" />
        <span :class="[dangerText, 'min-w-0 flex-1 truncate']" :title="item.error ?? ''">{{ item.error || t("transfer.failed") }}</span>
      </template>
      <template v-else>
        <span :class="[dim, 'min-w-0 flex-1 truncate tabular-nums']" :title="meta(item)">{{ meta(item) }}</span>
        <span v-if="showPercent(item)" :class="[dim, 'shrink-0 tabular-nums']">{{ percent(item) }}%</span>
      </template>
    </div>
  </div>
</template>
