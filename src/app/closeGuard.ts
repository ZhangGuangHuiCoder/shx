// 关闭主窗口不再直接退出：可选择后台运行（保留会话与隧道）或断开退出。
// 处置方式由设置 closeAction 决定：ask 每次询问（默认），quit / background 直接执行。
// 托盘“退出”也走同一流程（事件 app:quit）。
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { TriangleAlert } from "@lucide/vue";
import { t } from "@/shared/i18n";
import { ask } from "@/shared/ui";
import { useApp } from "@/shared/store";
import { hideToBackground, revealWindow } from "@/app/window";

/** 询问结果；关闭/取消为 null。 */
type Choice = "quit" | "background";

/** 进行中的询问，避免叠出多个对话框。 */
let asking: Promise<Choice | null> | null = null;

const openSessionCount = () => useApp().tabs.filter((tab) => tab.status !== "closed").length;

/** 退出会造成的影响，用于询问文案；没有时为空串。 */
export function quitConsequences(): string {
  const count = openSessionCount();
  const lines = [count ? t("app.quitBody", { count }) : "", useApp().tunnel ? t("app.quitTunnel") : ""];
  return lines.filter(Boolean).join("\n");
}

/** 关闭时的处置：按设置直接决定，或询问。 */
function resolveChoice(): Promise<Choice | null> {
  const action = useApp().settings.closeAction;
  if (action === "quit" || action === "background") return Promise.resolve(action);
  const consequences = quitConsequences();
  if (!asking) {
    // 窗口可能已隐藏或最小化，先让询问可见。
    void revealWindow();
    asking = ask<Choice>({
      icon: TriangleAlert,
      danger: true,
      title: t("app.quitTitle"),
      content: consequences || t("app.quitEmpty"),
      actions: [
        { value: "background", label: t("app.quitBackground"), tone: "primary" },
        // 没有可断开的连接时，不说“断开并退出”。
        { value: "quit", label: t(consequences ? "app.quitOk" : "app.quitPlain"), tone: "danger" },
      ],
    }).finally(() => (asking = null));
  }
  return asking;
}

export async function installCloseGuard() {
  await getCurrentWindow().onCloseRequested(async (event) => {
    const choice = await resolveChoice();
    // 退出：放行默认关闭（销毁 → 结束进程）。
    if (choice === "quit") return;
    event.preventDefault();
    if (choice === "background") await hideToBackground();
  });
  // 托盘“退出”：交回统一的处置流程。
  await listen("app:quit", () => void quit());
}

export async function quit() {
  const choice = await resolveChoice();
  if (choice === "quit") await getCurrentWindow().destroy();
  else if (choice === "background") await hideToBackground();
}
