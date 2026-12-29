//! TUN 模式：类似 VPN，本机流量经 SSH 服务器转发。
//!
//! 虚拟网卡 + 路由把流量引入，用户态协议栈还原 TCP 连接，每条连接开一个 direct-tcpip 通道。
//! 仅支持 IPv4 TCP（及 DNS）；服务器端无需 root 或安装任何东西。开启期间屏蔽非本地 IPv6 出口，
//! 避免 IPv6 绕过隧道。DNS 查询经隧道转给远端系统 DNS 解析器，并把系统 DNS 临时改为该解析器，
//! 关闭时还原。
//! 其余只改动网卡和路由（及 macOS 接管本地网络时的两处路由，见 `route::table::Takeover`），关闭时全部还原。
//!
//! - 本文件：开关、状态与前端命令。
//! - `route.rs`：分流规则与路由表。
//! - `stack.rs`：用户态协议栈，TCP 和 DNS 转发。
//! - `helper.rs`：提权助手进程，负责建网卡和加路由；`wire.rs` 为双方协议。
//! - `macos.rs`、`windows.rs`：平台相关的提权与通信。

// 未实现的平台上助手相关代码闲置。
#![cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]

mod route;
mod stack;
mod wire;

#[cfg(any(target_os = "macos", windows))]
pub mod helper;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod os;
#[cfg(windows)]
#[path = "windows.rs"]
mod os;

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager as _, State};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use self::route::{Cidr, Local, Rule, Rules, Via};
use self::stack::{Conn, Dialer, Tunnel};
use self::wire::FrameWriter;
use crate::error::{AppError, Result};
use crate::i18n::tr;
use crate::ssh::{AppState, Session};

/// 连接在本机终结，MTU 可以开得很大以减少开销。
pub const MTU: u16 = 9000;
/// 网卡地址，取自测试保留网段。
pub const TUN_ADDR: Ipv4Addr = Ipv4Addr::new(198, 19, 255, 253);
pub const TUN_PREFIX: u8 = 30;
/// Windows 网卡 IPv6 地址（仅用于把被屏蔽的 IPv6 路由到网卡后丢弃，文档保留网段）。
#[cfg(windows)]
pub const TUN_V6_ADDR: std::net::Ipv6Addr = std::net::Ipv6Addr::new(0x2001, 0xdb8, 0xffff, 0, 0, 0, 0, 1);
#[cfg(windows)]
pub const TUN_V6_PREFIX: u8 = 126;
/// 路由条数上限。
pub const MAX_ROUTES: usize = 1024;

/// 规则条数上限。
const MAX_RULES: usize = 256;
/// 关闭时等待助手撤除网卡的超时。
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(15);
/// 开启前探测通道的超时。
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// 探测远端 DNS 的超时。
const RESOLVER_TIMEOUT: Duration = Duration::from_secs(3);
/// 读取远端 DNS 配置的超时。
const DISCOVER_TIMEOUT: Duration = Duration::from_secs(6);

#[cfg(not(any(target_os = "macos", windows)))]
mod helper {
    use super::*;

    pub struct Link {
        pub device: String,
        pub warning: Option<String>,
        pub stream: tokio::io::DuplexStream,
    }

    pub async fn open(_routes: Vec<Cidr>, _server: IpAddr, _dns: Option<Ipv4Addr>) -> Result<Link> {
        Err(AppError::msg(tr("当前系统暂不支持隧道", "The tunnel is not supported on this system")))
    }
}

#[derive(Deserialize, Debug)]
struct RuleText {
    net: String,
    via: Via,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// 兜底走向。
    default: Via,
    #[serde(default)]
    rules: Vec<RuleText>,
    /// 本机网段的走向（网段自动探测）；None 表示不特殊处理。
    #[serde(default)]
    lan: Option<Via>,
}

impl Config {
    /// 校验规则；无隧道路由等情况由 [`routes`] 报告。
    fn explicit(&self) -> Result<Rules> {
        if self.rules.len() > MAX_RULES {
            return Err(AppError::msg(tr("规则数量超出上限", "Too many rules")));
        }
        // 只支持 IPv4，IPv6 网段视为非法。
        let parse = |rule: &RuleText| match rule.net.parse() {
            Ok(net) => Ok(Rule { net, via: rule.via }),
            Err(()) => Err(AppError::msg(format!("{}{}", tr("无效的 IPv4 网段：", "Invalid IPv4 network: "), rule.net))),
        };
        let list = self.rules.iter().map(parse).collect::<Result<Vec<Rule>>>()?;
        Ok(Rules { default: self.default, list })
    }

    /// 用户规则加上本地网络规则；local 为本机直连网络。
    fn rules(&self, explicit: &Rules, local: &Local) -> Rules {
        // 虚拟机/容器内部网络总是直连；本机网络按“本地网络”规则走。同网段以用户规则为准。
        let via = |lan: &route::Lan| if lan.uplink { self.lan } else { Some(Via::Direct) };
        let named = |net: &Cidr| explicit.list.iter().any(|rule| rule.net == *net);
        let implied = local.lans.iter().filter(|lan| !named(&lan.net)).filter_map(|lan| Some(Rule { net: lan.net, via: via(lan)? }));
        Rules { default: self.default, list: implied.chain(explicit.list.iter().copied()).collect() }
    }
}

/// 进隧道的网段，各加一条路由；never 为永不进隧道的地址。
fn routes(rules: &Rules, never: &[Cidr], local: &Local) -> Result<Vec<Cidr>> {
    let routes = route::outrank(route::plan(rules, never), &local.shadows());
    // 全直连或过于零碎时报错，不开空隧道。
    if routes.is_empty() {
        return Err(AppError::msg(tr("没有流量会走隧道，请检查规则", "No traffic would use the tunnel; check the rules")));
    }
    if routes.len() > MAX_ROUTES {
        return Err(AppError::msg(tr("规则把网段切得太碎，请减少或合并", "The rules split the networks into too many routes; remove or merge some")));
    }
    Ok(routes)
}

async fn local() -> Local {
    #[cfg(any(target_os = "macos", windows))]
    return tokio::task::spawn_blocking(route::table::local).await.unwrap_or_default();
    #[cfg(not(any(target_os = "macos", windows)))]
    Local::default()
}

fn resolvers() -> Vec<Ipv4Addr> {
    #[cfg(any(target_os = "macos", windows))]
    return os::resolvers();
    #[cfg(not(any(target_os = "macos", windows)))]
    Vec::new()
}

/// 本地解析器的隧道转发目标。
#[derive(Clone, Copy, Debug, PartialEq)]
struct DnsForward {
    /// 远端实际连接并查询的 DNS 服务器。
    remote: Ipv4Addr,
    /// 该本地解析器原本不在隧道路由内：非 53 端口仍走本地直连，避免路由器管理页等失效。
    local: bool,
}

type DnsForwards = HashMap<Ipv4Addr, DnsForward>;

struct DnsPlan {
    forwards: DnsForwards,
    /// 远端没有可用解析器，保持直连的本地解析器。
    direct: Vec<Ipv4Addr>,
    /// 原本不在隧道路由内、需要单独加主机路由的解析器。
    routes: Vec<Cidr>,
    /// 远端可达且可设为系统 DNS 的解析器；用于让系统 DNS 与实际查询的服务器一致。
    system: Option<Ipv4Addr>,
}

/// 需要接管转发的本机解析器：排除永不进隧道的地址（回环、链路本地、本机地址、服务器）
/// 以及被规则明确设为直连的地址。
fn dns_candidates(resolvers: &[Ipv4Addr], explicit: &Rules, never: &[Cidr], local: &Local) -> Vec<Ipv4Addr> {
    let mut list: Vec<Ipv4Addr> = resolvers
        .iter()
        .copied()
        .filter(|ip| {
            let host = Cidr::host(*ip);
            !never.iter().any(|hole| hole.contains(*ip))
                && !local.lans.iter().any(|lan| lan.addr == *ip)
                && explicit.ruling(&host).map_or(true, |rule| rule.via != Via::Direct)
        })
        .collect();
    list.sort();
    list.dedup();
    list
}

/// 从 resolv.conf 文本提取 IPv4 nameserver。
fn nameservers(text: &str) -> Vec<Ipv4Addr> {
    let server = |line: &str| {
        let mut words = line.split_whitespace();
        (words.next() == Some("nameserver")).then(|| words.next()?.parse().ok()).flatten()
    };
    text.lines().filter_map(server).collect()
}

/// 提取文本中的 IPv4 地址。
fn addresses(text: &str) -> Vec<Ipv4Addr> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter_map(|token| token.parse().ok()).collect()
}

/// 读取远端系统配置的 IPv4 DNS 服务器；读取失败返回空。
async fn remote_resolvers(session: &Session) -> Vec<Ipv4Addr> {
    let windows = crate::sftp::is_windows_session(session).await;
    let command = if windows {
        r#"powershell -NoProfile -Command "(Get-DnsClientServerAddress -AddressFamily IPv4).ServerAddresses""#
    } else {
        "cat /etc/resolv.conf /run/systemd/resolve/resolv.conf 2>/dev/null"
    };
    let Ok(Ok(output)) = tokio::time::timeout(DISCOVER_TIMEOUT, session.exec(command)).await else {
        return Vec::new();
    };
    let list = if windows { addresses(&output.stdout) } else { nameservers(&output.stdout) };
    let mut unique = Vec::new();
    for ip in list {
        if !unique.contains(&ip) {
            unique.push(ip);
        }
    }
    unique
}

async fn answers_dns(session: &Session, ip: Ipv4Addr) -> bool {
    matches!(probe(session, &ip.to_string(), stack::DNS_PORT, RESOLVER_TIMEOUT).await, Some(Ok(())))
}

/// 读取远端 DNS 配置并选定一个可达的解析器，本机解析器的查询都经隧道转给它；
/// 远端没有可用解析器时保持直连并报告。原本不在隧道路由内的解析器需要额外的主机路由。
async fn plan_dns(session: &Session, resolvers: &[Ipv4Addr], explicit: &Rules, never: &[Cidr], planned: &[Cidr], local: &Local) -> DnsPlan {
    let candidates = dns_candidates(resolvers, explicit, never, local);
    let mut plan = DnsPlan { forwards: HashMap::new(), direct: Vec::new(), routes: Vec::new(), system: None };
    if candidates.is_empty() {
        return plan;
    }
    let remote = remote_resolvers(session).await;
    let reachable = futures::future::join_all(remote.iter().map(|ip| answers_dns(session, *ip))).await;
    let reachable: Vec<Ipv4Addr> = remote.into_iter().zip(reachable).filter_map(|(ip, ok)| ok.then_some(ip)).collect();
    let Some(target) = reachable.first().copied() else {
        plan.direct = candidates;
        return plan;
    };
    // 回环、链路本地、服务器和本机地址不能作为本机系统 DNS，否则查询会打回本机或切断 SSH。
    let usable = |ip: Ipv4Addr| ip.octets()[0] != 0 && !never.iter().any(|hole| hole.contains(ip));
    plan.system = reachable.into_iter().find(|ip| usable(*ip));
    for ip in candidates {
        let covered = planned.iter().any(|net| net.contains(ip));
        if !covered {
            plan.routes.push(Cidr::host(ip));
        }
        plan.forwards.insert(ip, DnsForward { remote: target, local: !covered });
    }
    plan
}

fn direct_warning(direct: &[Ipv4Addr]) -> Option<String> {
    if direct.is_empty() {
        return None;
    }
    let list: Vec<String> = direct.iter().map(Ipv4Addr::to_string).collect();
    let what = tr("远端 DNS 不可用，本机 DNS 保持直连：", "The remote DNS resolver is unavailable, so local DNS stays direct: ");
    Some(format!("{what}{}", list.join(tr("、", ", "))))
}

#[derive(Clone, Copy, Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
enum StateKind {
    Running,
    /// SSH 已断开，等待前端重连；流量仍被导入隧道但无法送出。
    Reconnecting,
    Stopped,
}

/// 通过 `tunnel-update` 事件发给前端。
#[derive(Clone, Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    state: StateKind,
    device: String,
    /// 只有该地址绕开隧道，重连须连同一地址。
    server: String,
    warning: Option<String>,
    error: Option<String>,
    connections: u64,
    up: u64,
    down: u64,
}

struct Core {
    device: String,
    server: IpAddr,
    warning: Option<String>,
    /// 断开到重连期间为 None。
    session: Arc<RwLock<Option<Arc<Session>>>>,
    tunnel: Arc<Tunnel>,
}

impl Core {
    fn status(&self, state: StateKind, error: Option<String>) -> Status {
        Status {
            state,
            device: self.device.clone(),
            server: self.server.to_string(),
            warning: self.warning.clone(),
            error,
            connections: self.tunnel.connections.load(Ordering::Relaxed),
            up: self.tunnel.up.load(Ordering::Relaxed),
            down: self.tunnel.down.load(Ordering::Relaxed),
        }
    }

    fn current(&self) -> Status {
        let state = if self.session.read().is_some() { StateKind::Running } else { StateKind::Reconnecting };
        self.status(state, None)
    }
}

struct Active {
    core: Arc<Core>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

/// 同一时刻至多一条隧道。
#[derive(Default, Clone)]
pub struct Manager {
    // Arc 包一层，让 AppState 可以克隆给工作线程。
    active: Arc<Mutex<Option<Active>>>,
    /// 启动中，禁止再次启动。
    starting: Arc<AtomicBool>,
}

struct Starting<'a>(&'a AtomicBool);

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Manager {
    fn begin(&self) -> Result<Starting<'_>> {
        if self.active.lock().is_some() || self.starting.swap(true, Ordering::SeqCst) {
            return Err(AppError::msg(tr("隧道已在运行", "The tunnel is already running")));
        }
        Ok(Starting(&self.starting))
    }
}

/// 每条连接用当前 SSH 连接开一个 direct-tcpip 通道。
/// DNS 查询改发往远端解析器；被接管的本地解析器上非 53 端口的连接仍直连本地。
fn ssh_dialer(slot: Arc<RwLock<Option<Arc<Session>>>>, forwards: Arc<DnsForwards>) -> Dialer {
    Arc::new(move |host, port, from| {
        let session = slot.read().clone();
        let forwards = forwards.clone();
        Box::pin(async move {
            let mut host = host;
            if let Ok(ip) = host.parse::<Ipv4Addr>() {
                if let Some(forward) = forwards.get(&ip) {
                    if port == stack::DNS_PORT {
                        host = forward.remote.to_string();
                    } else if forward.local {
                        return Ok(Box::new(tokio::net::TcpStream::connect((ip, port)).await?) as Conn);
                    }
                }
            }
            let session = session.ok_or(io::ErrorKind::NotConnected)?;
            let opening = session.handle.channel_open_direct_tcpip(host, u32::from(port), from.ip().to_string(), u32::from(from.port()));
            Ok(Box::new(opening.await.map_err(io::Error::other)?.into_stream()) as Conn)
        })
    })
}

/// 服务器明确拒绝转发（如 AllowTcpForwarding no），连接失败或超时不算。
fn forbidden(error: &russh::Error) -> bool {
    matches!(error, russh::Error::ChannelOpenFailure(russh::ChannelOpenFailure::AdministrativelyProhibited))
}

/// 在请求授权前探测服务器是否允许转发；只有明确拒绝才报错。
fn check_forwarding(reply: &Option<std::result::Result<(), russh::Error>>) -> Result<()> {
    match reply {
        Some(Err(error)) if forbidden(error) => Err(AppError::msg(tr(
            "服务器禁止 TCP 转发（AllowTcpForwarding），隧道无法使用",
            "The server does not allow TCP forwarding (AllowTcpForwarding); the tunnel cannot work",
        ))),
        _ => Ok(()),
    }
}

/// 试开通道后立即关闭；超时返回 None。
async fn probe(session: &Session, host: &str, port: u16, timeout: Duration) -> Option<std::result::Result<(), russh::Error>> {
    let opening = session.handle.channel_open_direct_tcpip(host, u32::from(port), "127.0.0.1", 0);
    let opened = tokio::time::timeout(timeout, opening).await.ok()?;
    Some(match opened {
        Ok(channel) => {
            let _ = channel.close().await;
            Ok(())
        }
        Err(error) => Err(error),
    })
}

async fn probe_server(session: &Session) -> Option<std::result::Result<(), russh::Error>> {
    probe(session, "127.0.0.1", session.peer.port(), PROBE_TIMEOUT).await
}

/// 能开通道或被拒绝都说明连接正常。
fn answered(reply: &Option<std::result::Result<(), russh::Error>>) -> bool {
    matches!(reply, Some(Ok(()) | Err(russh::Error::ChannelOpenFailure(_))))
}

/// 请助手收尾并等待完成（撤网卡、还原路由后才断开连接）。
async fn shut<R, W>(reader: &mut R, writer: &mut FrameWriter<W>)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let cleanup = async {
        let _ = writer.close().await;
        let _ = tokio::io::copy(reader, &mut tokio::io::sink()).await;
    };
    let _ = tokio::time::timeout(CLEANUP_TIMEOUT, cleanup).await;
}

/// 每秒检查连接、状态和流量，永不返回。
async fn watch(app: &AppHandle, core: &Core) {
    let mut last = core.current();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tick.tick().await;
        let lost = core.session.read().as_ref().is_some_and(|session| session.handle.is_closed());
        if lost {
            *core.session.write() = None;
        }
        let status = core.current();
        if status != last {
            let _ = app.emit("tunnel-update", &status);
            last = status;
        }
    }
}

/// 守护隧道直到被关闭或与助手断开。
async fn supervise<S>(app: AppHandle, core: Arc<Core>, stream: S, stopped: oneshot::Receiver<()>)
where
    S: AsyncRead + AsyncWrite + Send + Unpin,
{
    let (mut reader, writer) = tokio::io::split(stream);
    let mut writer = FrameWriter::new(writer);
    let broken = tokio::select! {
        error = stack::run(&mut reader, &mut writer, core.tunnel.clone()) => Some(error),
        _ = stopped => None,
        _ = watch(&app, &core) => None,
    };
    shut(&mut reader, &mut writer).await;

    {
        let state = app.state::<AppState>();
        let mut active = state.tunnel.active.lock();
        if active.as_ref().is_some_and(|active| Arc::ptr_eq(&active.core, &core)) {
            *active = None;
        }
    }
    let error = broken.map(|e| format!("{}{e}", tr("隧道异常中断：", "The tunnel stopped unexpectedly: ")));
    let _ = app.emit("tunnel-update", core.status(StateKind::Stopped, error));
}

#[tauri::command]
pub fn tunnel_supported() -> bool {
    cfg!(any(target_os = "macos", windows))
}

#[derive(Clone, Copy, Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum HelperState {
    /// 未安装，每次开启都需授权。
    Missing,
    /// 版本过旧，下次开启时需更新并授权一次。
    Outdated,
    /// 已安装当前版本，开启无需授权。
    Installed,
}

/// 不需要助手的系统返回 None。
#[tauri::command]
pub async fn tunnel_helper() -> Option<HelperState> {
    // 比对文件属阻塞操作，放到阻塞线程。
    #[cfg(target_os = "macos")]
    return tokio::task::spawn_blocking(os::helper_state).await.ok();
    #[cfg(not(target_os = "macos"))]
    None
}

/// 安装（需授权）或卸载助手。
#[tauri::command]
pub async fn tunnel_helper_set(installed: bool) -> Result<()> {
    #[cfg(target_os = "macos")]
    return if installed { os::install_helper().await } else { os::remove_helper().await };
    #[cfg(not(target_os = "macos"))]
    Err(AppError::msg(format!("{}{installed}{}", tr("当前系统暂不支持（", "Not supported on this system ("), tr("）", ")"))))
}

/// 本机网段，供界面说明。
#[tauri::command]
pub async fn tunnel_local() -> Vec<String> {
    let mut nets: Vec<String> = local().await.lans.iter().filter(|lan| lan.uplink).map(|lan| lan.net.to_string()).collect();
    nets.dedup();
    nets
}

/// 开启隧道，需管理员权限，拒绝时以 cancelled 失败。
#[tauri::command]
pub async fn tunnel_start(app: AppHandle, state: State<'_, AppState>, session_id: String, config: Config) -> Result<Status> {
    let session = state.session(&session_id)?;
    let _starting = state.tunnel.begin()?;

    let server = session.peer.ip();
    // 先规划路由并探测转发，失败则不必请求授权。
    let local = local().await;
    let explicit = config.explicit()?;
    let rules = config.rules(&explicit, &local);
    let mut never = route::never(server, &local);
    let mut planned = routes(&rules, &never, &local)?;
    // 探测与读取远端 DNS 并发进行。
    let local_resolvers = resolvers();
    let (before, mut dns) = tokio::join!(probe_server(&session), plan_dns(&session, &local_resolvers, &explicit, &never, &planned, &local));
    check_forwarding(&before)?;
    if dns.direct.iter().any(|ip| planned.iter().any(|net| net.contains(*ip))) {
        never.extend(dns.direct.iter().copied().map(Cidr::host));
        planned = routes(&rules, &never, &local)?;
    }
    // 接管原本直连的解析器需要额外的主机路由；已覆盖时不重复。
    for host in dns.routes.drain(..) {
        if !planned.iter().any(|net| net.contains(host.addr)) {
            planned.push(host);
        }
    }
    // 系统 DNS 改为远端解析器后，其查询也须经隧道，否则会直连远端可能不可达的地址。
    if let Some(system) = dns.system {
        if !planned.iter().any(|net| net.contains(system)) {
            planned.push(Cidr::host(system));
        }
    }
    let mut link = helper::open(planned, server, dns.system).await?;

    // 改路由后承载连接可能断开（接管本地路由时尤甚），此时撤销并报错；改路由前就不应答的不验证。
    if answered(&before) && !answered(&probe_server(&session).await) {
        let (mut reader, writer) = tokio::io::split(&mut link.stream);
        shut(&mut reader, &mut FrameWriter::new(writer)).await;
        return Err(AppError::msg(tr(
            "开启后与服务器的连接中断，隧道已撤销。可以把“本地网络”设为直连再试",
            "The connection to the server broke once the tunnel was up, so it was taken down. Try again with “Local Network” set to direct",
        )));
    }
    let warnings: Vec<String> = link.warning.take().into_iter().chain(direct_warning(&dns.direct)).collect();
    let warning = (!warnings.is_empty()).then(|| warnings.join(tr("；", "; ")));

    let slot = Arc::new(RwLock::new(Some(session)));
    let tunnel = Arc::new(Tunnel::new(ssh_dialer(slot.clone(), Arc::new(dns.forwards))));
    let core = Arc::new(Core { device: link.device, server, warning, session: slot, tunnel });
    let status = core.current();

    let (stop, stopped) = oneshot::channel();
    // 先登记再启动守护任务，避免其结束时先于登记注销。
    let mut active = state.tunnel.active.lock();
    let task = tokio::spawn(supervise(app, core.clone(), link.stream, stopped));
    *active = Some(Active { core, stop, task });
    Ok(status)
}

/// 把隧道接到重连后的新会话。
#[tauri::command]
pub fn tunnel_attach(app: AppHandle, state: State<'_, AppState>, session_id: String) -> Result<Status> {
    let session = state.session(&session_id)?;
    let active = state.tunnel.active.lock();
    let Some(active) = active.as_ref() else {
        return Err(AppError::msg(tr("隧道未运行", "The tunnel is not running")));
    };
    let core = &active.core;
    // 只有原地址绕开隧道，否则连接会被隧道吞掉。
    if session.peer.ip() != core.server {
        return Err(AppError::msg(tr("服务器地址已变更，请重新开启隧道", "The server address has changed; turn the tunnel on again")));
    }
    *core.session.write() = Some(session);
    let status = core.current();
    let _ = app.emit("tunnel-update", &status);
    Ok(status)
}

/// 返回时网卡和路由已撤除；未开启时无操作。
#[tauri::command]
pub async fn tunnel_stop(state: State<'_, AppState>) -> Result<()> {
    let active = state.tunnel.active.lock().take();
    if let Some(Active { stop, task, .. }) = active {
        let _ = stop.send(());
        let _ = task.await;
    }
    Ok(())
}

#[tauri::command]
pub fn tunnel_status(state: State<'_, AppState>) -> Option<Status> {
    state.tunnel.active.lock().as_ref().map(|active| active.core.current())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nameservers_and_addresses() {
        let conf = "# comment\nnameserver 192.168.1.1\nsearch lan\nnameserver 10.0.0.53\nnameserver fe80::1\n";
        assert_eq!(nameservers(conf), vec![Ipv4Addr::new(192, 168, 1, 1), Ipv4Addr::new(10, 0, 0, 53)]);
        assert_eq!(addresses("192.168.1.1\r\n223.5.5.5\r\n"), vec![Ipv4Addr::new(192, 168, 1, 1), Ipv4Addr::new(223, 5, 5, 5)]);
    }

    #[test]
    fn dns_candidates_skip_local_and_explicit_direct() {
        let server = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10));
        let local = Local::default();
        let never = route::never(server, &local);
        let explicit = Rules { default: Via::Tunnel, list: Vec::new() };
        let resolvers = [
            Ipv4Addr::new(192, 168, 1, 1),
            Ipv4Addr::new(8, 8, 8, 8),
            Ipv4Addr::new(127, 0, 0, 53),
            Ipv4Addr::new(203, 0, 113, 10),
        ];
        assert_eq!(
            dns_candidates(&resolvers, &explicit, &never, &local),
            vec![Ipv4Addr::new(8, 8, 8, 8), Ipv4Addr::new(192, 168, 1, 1)]
        );
        // 规则明确直连的解析器不接管。
        let direct = Rules {
            default: Via::Tunnel,
            list: vec![Rule { net: "192.168.1.0/24".parse().unwrap(), via: Via::Direct }],
        };
        assert_eq!(dns_candidates(&resolvers, &direct, &never, &local), vec![Ipv4Addr::new(8, 8, 8, 8)]);
        // 本机自己的地址不接管。
        let own = Local {
            lans: vec![route::Lan {
                interface: 1,
                addr: Ipv4Addr::new(192, 168, 1, 5),
                net: "192.168.1.0/24".parse().unwrap(),
                uplink: true,
            }],
            pinned: Vec::new(),
        };
        let never = route::never(server, &own);
        let resolvers = [Ipv4Addr::new(192, 168, 1, 5), Ipv4Addr::new(192, 168, 1, 1)];
        assert_eq!(dns_candidates(&resolvers, &explicit, &never, &own), vec![Ipv4Addr::new(192, 168, 1, 1)]);
    }
}
