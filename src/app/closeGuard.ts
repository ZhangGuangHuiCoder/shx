// 关闭主窗口与主动退出分开处置：
// - 关闭窗口按设置 closeAction：ask 每次询问，quit 直接退出，background 后台运行。
// - 主动退出（菜单、托盘事件 app:quit）始终退出，不会被“后台运行”吞掉；有会话或隧道且未设直接退出时先确认。
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { TriangleAlert } from "@lucide/vue";
import { t } from "@/shared/i18n";
import { ask, confirm } from "@/shared/ui";
import { useApp } from "@/shared/store";
import { hideToBackground, revealWindow } from "@/app/window";

/** 询问结果；关闭/取消为 null。 */
type Choice = "quit" | "background";

/** 进行中的询问，避免叠出多个对话框。 */
let asking: Promise<Choice | null> | null = null;
/** 进行中的退出确认，避免叠出多个对话框。 */
let confirming: Promise<boolean> | null = null;
/** 正在退出，忽略重复触发。 */
let quitting = false;

const openSessionCount = () => useApp().tabs.filter((tab) => tab.status !== "closed").length;

/** 退出会造成的影响，用于询问文案；没有时为空串。 */
export function quitConsequences(): string {
  const count = openSessionCount();
  const lines = [count ? t("app.quitBody", { count }) : "", useApp().tunnel ? t("app.quitTunnel") : ""];
  return lines.filter(Boolean).join("\n");
}

/** 关闭窗口时的询问：后台运行或退出；取消为 null。 */
function askChoice(): Promise<Choice | null> {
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

/** 关闭窗口时的处置：按设置直接决定，或询问。 */
function resolveClose(): Promise<Choice | null> {
  const action = useApp().settings.closeAction;
  if (action === "quit" || action === "background") return Promise.resolve(action);
  return askChoice();
}

/** 主动退出前的确认：已设直接退出或没有影响时不询问。 */
function confirmQuit(): Promise<boolean> {
  const consequences = quitConsequences();
  if (useApp().settings.closeAction === "quit" || !consequences) return Promise.resolve(true);
  if (!confirming) {
    // 窗口可能已隐藏或最小化，先让确认可见。
    void revealWindow();
    confirming = confirm(t("app.quitTitle"), consequences, { danger: true, ok: t("app.quitOk") }).finally(() => (confirming = null));
  }
  return confirming;
}

export async function installCloseGuard() {
  await getCurrentWindow().onCloseRequested(async (event) => {
    const choice = await resolveClose();
    // 退出：放行默认关闭（销毁 → 结束进程）。
    if (choice === "quit") return;
    event.preventDefault();
    if (choice === "background") await hideToBackground();
  });
  // 托盘“退出”：交回统一的退出流程。
  await listen("app:quit", () => void quit());
}

export async function quit() {
  if (quitting) return;
  quitting = true;
  try {
    if (!(await confirmQuit())) return;
    await getCurrentWindow().destroy();
  } finally {
    quitting = false;
  }
}
