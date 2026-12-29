//! macOS：Unix socket 通信，osascript 密码框提权。
//!
//! 可安装免密助手（[`install_helper`]）：root 所有、带 setuid 的程序副本。
//! 任何程序都能调用它，因此只允许助手用法（[`dispatch`]），参数仍受 helper.rs 校验约束。

use std::io;
use std::net::Ipv4Addr;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tokio::net::{UnixListener, UnixStream};
use tokio::signal::unix::{signal, SignalKind};
use tun_rs::DeviceBuilder;

use super::helper::{denied, not_started, CONNECT_TIMEOUT};
use super::HelperState;
use crate::error::{AppError, Result};
use crate::i18n::tr;
use crate::ssh::sh_quote;

const OSASCRIPT: &str = "/usr/bin/osascript";
/// 免密助手路径，目录仅 root 可写。
const INSTALLED_DIR: &str = "/Library/PrivilegedHelperTools";
const INSTALLED: &str = "/Library/PrivilegedHelperTools/cn.ofis.shx.tun-helper";
/// 让免密助手卸载自身的参数。
const REMOVE: &str = "--tun-helper-remove";

pub type Stream = UnixStream;

// ---- 主进程侧 ----

/// 仅本用户可访问的临时目录，存放 socket，用完即删。
struct SocketDir(PathBuf);

impl SocketDir {
    fn create() -> io::Result<Self> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        // socket 路径长度有限（约 100 字节）。
        let dir = std::env::temp_dir().join(format!("shx-{}", &id[..8]));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Self(dir))
    }

    fn socket(&self) -> PathBuf {
        self.0.join("tun.sock")
    }
}

impl Drop for SocketDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.socket());
        let _ = std::fs::remove_dir(&self.0);
    }
}

/// AppleScript 字符串字面量转义。
fn applescript_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// 以管理员身份执行命令的 AppleScript，prompt 为密码框说明。
fn elevation_script(command: &str, prompt: &str) -> String {
    format!("do shell script {} with prompt {} with administrator privileges", applescript_string(command), applescript_string(prompt))
}

fn helper_command(exe: &Path, args: &[&str]) -> String {
    let mut command = sh_quote(&exe.to_string_lossy());
    for arg in args {
        command.push(' ');
        command.push_str(&sh_quote(arg));
    }
    command
}

/// 授权后以管理员身份执行命令并等待完成。
async fn elevate(command: String, prompt: &str) -> Result<()> {
    let script = elevation_script(&command, prompt);
    let run = tokio::task::spawn_blocking(move || Command::new(OSASCRIPT).args(["-e", &script]).output());
    let output = run.await.map_err(|e| AppError::msg(e.to_string()))??;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr);
    // 用户取消授权。
    if detail.contains("-128") {
        return Err(AppError::Cancelled);
    }
    Err(denied(detail.trim()))
}

pub async fn connect_helper() -> Result<Stream> {
    let dir = SocketDir::create()?;
    let socket = dir.socket();
    let listener = UnixListener::bind(&socket)?;

    let exe = std::env::current_exe()?;
    let socket = socket.to_string_lossy();
    let args = ["--tun-helper", &*socket];
    if helper_installed() {
        // 版本过旧，需更新并授权。
        let latest = exe.clone();
        if !blocking(move || same_file(&latest, Path::new(INSTALLED))).await? {
            install(&exe).await?;
        }
        let mut helper = Command::new(INSTALLED).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        // 回收子进程，避免僵尸进程。
        std::thread::spawn(move || helper.wait());
    } else {
        let prompt = tr("Shell Xplore 需要管理员权限以创建虚拟网卡和路由。", "Shell Xplore requires administrator privileges to create a virtual interface and routes.");
        // 助手放到后台运行，授权命令立即返回。
        elevate(format!("{} >/dev/null 2>&1 &", helper_command(&exe, &args)), prompt).await?;
    }

    let (stream, _) = tokio::time::timeout(CONNECT_TIMEOUT, listener.accept()).await.map_err(|_| not_started())??;
    // 只接受刚授权启动的助手。
    if stream.peer_cred()?.uid() != 0 {
        return Err(not_started());
    }
    Ok(stream)
}

// ---- 安装免密助手 ----

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(|e| AppError::msg(e.to_string()))
}

fn privileged(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.uid() == 0 && meta.mode() & 0o4000 != 0)
}

fn same_file(a: &Path, b: &Path) -> bool {
    let size = |path: &Path| std::fs::metadata(path).map(|meta| meta.len()).ok();
    size(a).is_some() && size(a) == size(b) && std::fs::read(a).ok() == std::fs::read(b).ok()
}

pub fn helper_installed() -> bool {
    privileged(Path::new(INSTALLED))
}

/// 已安装但与本程序不一致时报告为 Outdated（下次仍需授权）。
pub fn helper_state() -> HelperState {
    if !helper_installed() {
        return HelperState::Missing;
    }
    match std::env::current_exe() {
        Ok(exe) if same_file(&exe, Path::new(INSTALLED)) => HelperState::Installed,
        _ => HelperState::Outdated,
    }
}

async fn install(exe: &Path) -> Result<()> {
    let prompt = tr("Shell Xplore 将安装隧道助手，之后开启隧道无需密码。", "Shell Xplore will install the tunnel helper; turning on the tunnel will no longer require a password.");
    let copy = helper_command(Path::new("/usr/bin/install"), &["-o", "root", "-g", "wheel", "-m", "4755", &exe.to_string_lossy(), INSTALLED]);
    elevate(format!("/bin/mkdir -p {INSTALLED_DIR} && {copy}"), prompt).await
}

/// 安装免密助手（需最后一次授权）。
pub async fn install_helper() -> Result<()> {
    install(&std::env::current_exe()?).await
}

/// 卸载免密助手，由其自行删除，无需授权。
pub async fn remove_helper() -> Result<()> {
    if !helper_installed() {
        return Ok(());
    }
    let removed = blocking(|| Command::new(INSTALLED).arg(REMOVE).status()).await??;
    if removed.success() {
        return Ok(());
    }
    Err(AppError::msg(tr("无法移除隧道助手", "Could not remove the tunnel helper")))
}

// ---- 助手侧（以 root 身份运行） ----

extern "C" {
    fn getuid() -> u32;
    fn geteuid() -> u32;
}

/// 免密助手处理 `--tun-helper` 以外的命令；否则返回 None。
pub fn dispatch(command: &str) -> Option<i32> {
    // SAFETY: 无参数且不会失败的系统调用。
    let setuid = unsafe { geteuid() == 0 && getuid() != 0 };
    if !setuid {
        return None;
    }
    // setuid 副本只允许助手用法，拒绝其他用法。
    Some(match command {
        REMOVE => i32::from(std::fs::remove_file(INSTALLED).is_err()),
        _ => 1,
    })
}

pub async fn connect(address: &str) -> io::Result<Stream> {
    UnixStream::connect(address).await
}

/// 收到终止信号时返回。
pub async fn terminated() {
    let signals = (signal(SignalKind::terminate()), signal(SignalKind::interrupt()), signal(SignalKind::hangup()));
    let (Ok(mut terminate), Ok(mut interrupt), Ok(mut hangup)) = signals else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
        _ = hangup.recv() => {}
    }
}

/// 从 resolv.conf 读取系统 IPv4 DNS 服务器。
pub fn resolvers() -> Vec<Ipv4Addr> {
    std::fs::read_to_string("/etc/resolv.conf").map(|text| super::nameservers(&text)).unwrap_or_default()
}

pub fn configure(builder: DeviceBuilder) -> std::result::Result<DeviceBuilder, String> {
    Ok(builder)
}

// ---- 系统 DNS（隧道期间指向远端解析器） ----

const NETWORKSETUP: &str = "/usr/sbin/networksetup";

extern "C" {
    fn if_indextoname(ifindex: u32, ifname: *mut std::os::raw::c_char) -> *mut std::os::raw::c_char;
}

/// 修改前的 DNS 配置；离开作用域时还原。
pub struct DnsGuard {
    service: String,
    original: Vec<String>,
}

impl Drop for DnsGuard {
    fn drop(&mut self) {
        let mut args: Vec<String> = vec!["-setdnsservers".into(), self.service.clone()];
        if self.original.is_empty() {
            args.push("Empty".into());
        } else {
            args.extend(self.original.iter().cloned());
        }
        let _ = Command::new(NETWORKSETUP).args(&args).output();
        flush_dns();
    }
}

fn networksetup(args: &[&str]) -> std::result::Result<String, String> {
    let output = Command::new(NETWORKSETUP).args(args).output().map_err(|e| format!("{NETWORKSETUP}: {e}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(detail.trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn flush_dns() {
    let _ = Command::new("/usr/bin/dscacheutil").arg("-flushcache").output();
    let _ = Command::new("/usr/bin/killall").args(["-HUP", "mDNSResponder"]).output();
}

fn interface_name(index: u32) -> Option<String> {
    let mut buffer = [0 as std::os::raw::c_char; 32];
    // SAFETY: buffer 足够容纳接口名；失败返回空指针。
    if unsafe { if_indextoname(index, buffer.as_mut_ptr()) }.is_null() {
        return None;
    }
    // SAFETY: 成功时缓冲区以零结尾。
    unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr()) }.to_str().ok().map(str::to_string)
}

/// `networksetup -listnetworkserviceorder` 中对应网卡的服务名。
fn service_for_device(device: &str) -> Option<String> {
    let output = networksetup(&["-listnetworkserviceorder"]).ok()?;
    let mut name: Option<String> = None;
    for line in output.lines().map(str::trim) {
        let numbered = line.starts_with('(') && line.as_bytes().get(1).is_some_and(u8::is_ascii_digit);
        if numbered {
            name = line.split_once(") ").map(|(_, service)| service.to_string());
        } else if line.contains(&format!("Device: {device}")) {
            return name;
        }
    }
    None
}

fn current_dns(service: &str) -> std::result::Result<Vec<String>, String> {
    let output = networksetup(&["-getdnsservers", service])?;
    Ok(output
        .lines()
        .map(str::trim)
        .filter(|line| line.parse::<std::net::IpAddr>().is_ok())
        .map(str::to_string)
        .collect())
}

/// 将系统 DNS 改为 target，并返回还原用的句柄。
pub fn set_dns(interface: u32, target: Ipv4Addr) -> std::result::Result<DnsGuard, String> {
    let device = interface_name(interface).ok_or_else(|| format!("interface {interface} has no name"))?;
    let service = service_for_device(&device).ok_or_else(|| format!("no network service uses {device}"))?;
    let original = current_dns(&service)?;
    networksetup(&["-setdnsservers", &service, &target.to_string()])?;
    flush_dns();
    Ok(DnsGuard { service, original })
}
