<script setup lang="ts">
// 传输中的计数徽标：长方形边线上一段线条绕行（贪吃蛇），中间显示数量。
import { accentText } from "@/shared/ui-kit/styles";

defineProps<{ count: number }>();
</script>

<template>
  <span :class="[accentText, 'relative grid h-4.5 min-w-8 shrink-0 place-items-center px-1.5']">
    <svg class="pointer-events-none absolute inset-0 size-full" aria-hidden="true">
      <!-- stroke-width 4 被视口裁掉一半，露出 2px 边线。 -->
      <rect x="0" y="0" width="100%" height="100%" rx="5" fill="none" stroke="currentColor" stroke-width="4" class="opacity-20" />
      <rect
        x="0"
        y="0"
        width="100%"
        height="100%"
        rx="5"
        fill="none"
        stroke="currentColor"
        stroke-width="4"
        stroke-linecap="round"
        stroke-dasharray="22 160"
        class="snake"
      />
    </svg>
    <span class="relative text-[9px] leading-none font-semibold tabular-nums">{{ count }}</span>
  </span>
</template>
