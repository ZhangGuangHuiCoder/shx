import { shallowReactive } from "vue";

/** 主界面底部传输面板的展开状态。 */
export const transfersPanel = shallowReactive({ open: false });

export function toggleTransfersPanel() {
  transfersPanel.open = !transfersPanel.open;
}
