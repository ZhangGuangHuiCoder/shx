import type { Transfer } from "@/shared/api";

/** 未结束的传输状态。 */
const ACTIVE = ["queued", "packing", "running", "paused"];

export const isActive = (item: Transfer) => ACTIVE.includes(item.state);

export interface TransferSummary {
  /** 未结束的任务（含暂停），保持原顺序。 */
  active: Transfer[];
  /** 已结束的任务（完成、失败、取消），保持原顺序。 */
  finished: Transfer[];
  /** 未暂停的未结束任务数量（含排队、打包）。 */
  flowing: number;
  /** 暂停的任务数量。 */
  paused: number;
  /** 正在运行的任务速度之和。 */
  speed: number;
}

/** 汇总传输列表，供状态栏和传输面板共用。 */
export function summarizeTransfers(list: Transfer[]): TransferSummary {
  const active: Transfer[] = [];
  const finished: Transfer[] = [];
  let paused = 0;
  let speed = 0;
  for (const item of list) {
    if (!isActive(item)) {
      finished.push(item);
      continue;
    }
    active.push(item);
    if (item.state === "paused") paused++;
    else speed += item.speed;
  }
  return { active, finished, flowing: active.length - paused, paused, speed };
}
