<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="src/assets/slogan-dark.svg" />
    <img src="src/assets/slogan-light.svg" width="240" alt="Shell Xplore" />
  </picture>
</p>

<p align="center">始于 Shell，不止于 Shell。</p>

<p align="center"><a href="README.md">English</a> · 简体中文</p>

Shell Xplore 是一款桌面 SSH 客户端，把与远程主机相关的操作集中在同一窗口：终端、文件、隧道，更多能力持续扩展。无需账号，不经云端，所有数据保存在本机。

## 特性

- **终端**：基于 xterm.js，支持查找和多会话；可选 tmux 保活，断线后程序继续运行；可设置连接后自动执行的命令。
- **本地终端**：与远程会话并列打开本机 shell，可设置启动命令，并用文件管理器浏览本机文件。
- **文件**：SFTP 文件管理器，跟随终端 `cd`；目录树、收藏、权限修改、压缩解压；内置 Monaco 编辑器，支持多标签页，以及 JSON、CSS、HTML、TypeScript/JavaScript 语言服务。
- **传输**：上传下载队列，支持暂停、续传和重试；目录可在服务器端打包后下载。
- **命令助手**：内置近 300 条 Linux 命令和近 90 条 Windows 命令，支持搜索、收藏和自定义。
- **主机**：分组、置顶、图标与颜色；支持密码、私钥和 ssh-agent 认证；新建主机时提示常用用户名。
- **隧道**：经 SSH 主机转发本机流量，按路由规则自定义哪些网段走隧道、哪些直连；远端与本地网段重叠时由隧道接管。服务器端无需 root 权限或额外组件。
- **Hosts 管理**：为系统 hosts 文件维护多个命名方案，可在对话框或托盘中启用、停用。
- **托盘**：关闭窗口时可选择后台运行，保留会话与隧道；可保持电脑唤醒，支持无限期或定时。
- **其他**：深色与浅色主题，中英文界面，配置支持加密备份与恢复。

## 下载

在 [Releases](https://github.com/ZhangGuangHuiCoder/shx/releases) 下载 macOS（通用）或 Windows的安装包。安装包未签名，首次打开时系统会要求确认。

应用启动时自动检查更新，也可通过菜单“检查更新…”手动检查。更新包下载后以内置公钥验证签名。

## 构建

依赖 Bun 和 Rust 稳定版。

```bash
bun install
bun run tauri dev
bun run tauri build
```

发布新版本运行 `bun run release`：升级补丁版本号并推送标签，由
[release.yml](.github/workflows/release.yml) 构建、签名并发布安装包。仓库 Secrets 需配置
`TAURI_SIGNING_PRIVATE_KEY`。请妥善备份私钥：一旦丢失，已安装的应用将无法更新。

## 数据与安全

- **存储**：主机配置、已保存的密码和导入的私钥存放在应用的 localStorage 中，未加密。请仅在可信设备上使用“记住密码”。
- **主机指纹**：首次连接时确认并由应用保存，指纹变更时发出警告。不读写 `~/.ssh` 和系统钥匙串。
- **备份**：`.shxbak` 文件以内置于程序的密钥加密，不等同于口令保护。
- **Hosts 文件**：写入系统 hosts 时需管理员权限。只替换 Shell Xplore 标记的托管块，块外内容保持不变。方案存于应用配置目录的 `hosts.json`，不包含在 `.shxbak` 备份中。
- **隧道**：开启时需管理员权限。提权的助手进程仅负责创建虚拟网卡和路由，关闭隧道或退出 Shell Xplore 时一并移除；SSH 连接与凭据留在未提权的主进程。
  - 仅转发 IPv4 TCP；DNS 查询（UDP/TCP 53）改经隧道以 TCP 转给远端系统 DNS 解析器，远端不可用时保持直连并提示；开启期间把系统 DNS 临时改为该远端解析器（关闭时还原），状态栏中 DNS 与实际一致；其他 UDP 与 ICMP 被丢弃。开启期间屏蔽非本地 IPv6（保留本机回环、链路本地与本地网段），避免 IPv6 绕过隧道。
  - 规则里更具体的网段优先，未命中规则的流量按“其余流量”一项处理。走隧道的网段与本机所在网段重叠时（例如两边都是 192.168.1.0/24），隧道接管本地路由，该网段的地址指向远端；把规则表里的“本地网络”设为直连即可保留本地访问。虚拟机、容器使用的内部网段不受影响，除非规则点名。
  - macOS 的“免密助手”安装后是一个 root 所有的 setuid 程序。它无法识别调用者，本机其他程序也可调用它创建虚拟网卡和路由；可在隧道对话框里随时卸载。

## 技术栈

Tauri 2 · Rust · russh · russh-sftp · tokio · tun-rs · smoltcp · Vue 3 · Pinia · reka-ui · Tailwind CSS · xterm.js · Monaco · TypeScript · Vite

## 协议

[Apache-2.0](LICENSE)。随程序分发的第三方组件沿用各自的协议：

- [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono)
- [SIL Open Font License 1.1](https://github.com/JetBrains/JetBrainsMono/blob/master/OFL.txt)
- [Wintun](https://www.wintun.net)
- [Prebuilt Binaries License](https://www.wintun.net/docs/license)
