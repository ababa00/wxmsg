//! wxmsg 的 JSON HTTP 包装服务。
//!
//! 使用 axum + tokio 提供 HTTP API，把 `wxmsg` 的注入、发送、监听能力
//! 暴露给 Python/Node/Go 等语言调用。
//!
//! 本 crate 只接收运行参数并启动服务；配置文件的读写由调用方（GUI）负责。

mod callback;
mod plugins;
mod server;

pub use plugins::PluginRule;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;

/// 校验回调地址；当前只接受 `http://`。
pub fn validate_callback_url(url: &str) -> Result<(), String> {
    callback::validate_http_url(url)
}

/// HTTP 服务运行参数。
#[derive(Clone, Debug)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub token: Option<String>,
    /// 已启用的消息回调地址；每条消息会分别投递到每个地址。
    pub callback_urls: Vec<String>,
    /// 本账号自己的 wxid；注入成功时服务层自动下发给 Hook（用于私聊/自己发群的会话归一）。
    pub self_wxid: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 9999,
            token: None,
            callback_urls: Vec::new(),
            self_wxid: String::new(),
        }
    }
}

/// 当前服务状态快照。
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct ServiceStatus {
    pub injected: bool,
    pub listening: bool,
    pub queued: usize,
    pub callbacks: usize,
}

/// 最近收到的一条微信消息，供 GUI 展示。
#[derive(Clone, Debug, Serialize)]
pub struct MessageRecord {
    pub seq: u64,
    pub msg_type: i32,
    pub timestamp: u64,
    pub msg_id: u64,
    /// 会话 id（群 id / wxid）。
    pub from: String,
    /// 消息内容（群消息已剥离发送者前缀）。
    pub content: String,
    /// 实际发送者 wxid（群消息的发言人）。
    pub sender: String,
}

/// 不依赖 HTTP 的服务控制句柄。GUI 可以直接通过它控制同一套注入/监听状态。
#[derive(Clone)]
pub struct Service {
    state: Arc<server::AppState>,
}

impl Service {
    pub fn inject(&self) -> Result<(), String> {
        self.state.inject().map_err(|error| error.message)
    }

    pub fn unload(&self) -> Result<(), String> {
        self.state.unload().map_err(|error| error.message)
    }

    pub fn start_listen(&self) -> Result<(), String> {
        self.state.start_listen().map_err(|error| error.message)
    }

    pub fn stop_listen(&self) -> Result<(), String> {
        self.state.stop_listen().map_err(|error| error.message)
    }

    pub fn status(&self) -> ServiceStatus {
        ServiceStatus {
            injected: self.state.is_injected(),
            listening: self.state.is_listening(),
            queued: self.state.queued(),
            callbacks: self.state.callback_count(),
        }
    }

    /// 取最近 `limit` 条收到的消息，按接收顺序返回。
    pub fn recent_messages(&self, limit: usize) -> Vec<MessageRecord> {
        self.state.recent_messages(limit)
    }

    /// 当前启用的回调地址列表，供 GUI 概览页展示。
    pub fn callback_urls(&self) -> Vec<String> {
        self.state.callback_urls()
    }

    /// 运行时热更新回调地址列表（改配置后无需重启服务）。
    pub fn update_callbacks(&self, urls: Vec<String>) -> Result<(), String> {
        self.state.update_callback_urls(urls)
    }

    /// 运行时热更新 token（改配置后无需重启服务）。
    pub fn update_token(&self, token: Option<String>) {
        self.state.update_token(token);
    }

    /// 追加一条运行日志（供 GUI 把自己的操作也汇入统一日志流）。
    pub fn log_event(&self, kind: &str, text: impl AsRef<str>) {
        self.state.record(kind, text);
    }

    /// 取运行时事件日志快照（服务/回调/收发事件）。
    pub fn events(&self) -> Vec<String> {
        self.state.events_snapshot()
    }

    /// 清空运行时事件日志（GUI「清空视图」用）。
    pub fn clear_events(&self) {
        self.state.clear_events();
    }

    /// 运行时热更新插件规则（白名单/指令/开关）。
    pub fn update_plugins(&self, rules: Vec<PluginRule>) {
        self.state.update_plugins(rules);
    }

    /// 取当前生效的插件规则快照。
    pub fn plugin_rules(&self) -> Vec<PluginRule> {
        self.state.plugin_rules()
    }

    /// 告知 Hook 本账号自己的 wxid（用于归一私聊/自己发的群消息会话）。
    pub fn set_self_wxid(&self, wxid: &str) -> Result<(), String> {
        wxmsg::set_self_wxid(wxid)
    }

    /// 运行时更新 self_wxid（存入服务层；已注入时立即下发给 Hook）。
    pub fn update_self_wxid(&self, wxid: &str) {
        self.state.update_self_wxid(wxid);
    }
}

/// 已启动的 HTTP 服务。停止或 drop 时会关闭监听线程。
pub struct HttpServer {
    service: Service,
    addr: SocketAddr,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl HttpServer {
    /// 在独立线程里启动 HTTP 服务，并等待端口绑定完成后返回。
    pub fn start(config: Config) -> Result<Self, String> {
        let callback_urls = config
            .callback_urls
            .iter()
            .map(|url| {
                validate_callback_url(url)?;
                Ok::<String, String>(url.clone())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let token = config.token.clone();
        let host = config.host.clone();
        let port = config.port;
        let self_wxid = config.self_wxid.clone();
        let (ready_tx, ready_rx) =
            std::sync::mpsc::sync_channel::<Result<(SocketAddr, Arc<server::AppState>), String>>(1);
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();

        let join = std::thread::Builder::new()
            .name("wxmsg-http".to_string())
            .spawn(move || {
                let result = (|| -> Result<(), String> {
                    let runtime = tokio::runtime::Builder::new_multi_thread()
                        .enable_all()
                        .build()
                        .map_err(|error| format!("创建 tokio 运行时失败: {error}"))?;
                    runtime.block_on(async move {
                        let listener =
                            tokio::net::TcpListener::bind((host.as_str(), port))
                                .await
                                .map_err(|error| format!("监听 {host}:{port} 失败: {error}"))?;
                        let addr = listener
                            .local_addr()
                            .map_err(|error| format!("读取监听地址失败: {error}"))?;
                        let state = Arc::new(server::AppState::new(token, callback_urls, self_wxid));
                        // 记录服务启动与回调配置，便于 GUI「运行日志」展示
                        state.record("服务", format!("HTTP 服务监听 http://{addr}"));
                        let urls = state.callback_urls();
                        if urls.is_empty() {
                            state.record("回调", "未配置回调地址");
                        } else {
                            state.record(
                                "回调",
                                format!("回调地址 {} 个: {}", urls.len(), urls.join(", ")),
                            );
                        }
                        let _ = ready_tx.send(Ok((addr, state.clone())));
                        axum::serve(listener, server::build_router(state))
                            .with_graceful_shutdown(async move {
                                let _ = shutdown_rx.await;
                            })
                            .await
                            .map_err(|error| format!("HTTP 服务异常: {error}"))
                    })
                })();
                if let Err(error) = result {
                    eprintln!("[wxmsg-http] 服务退出: {error}");
                }
            })
            .map_err(|error| format!("创建 HTTP 服务线程失败: {error}"))?;

        let (addr, state) = match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(value)) => value,
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                let _ = shutdown_tx.send(());
                return Err("启动 HTTP 服务超时".to_string());
            }
        };

        Ok(Self {
            service: Service { state },
            addr,
            shutdown: Some(shutdown_tx),
            join: Some(join),
        })
    }

    /// 当前实际监听地址（`port=0` 时也会返回系统分配的端口）。
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// 获取服务控制句柄；它可以在其他线程中使用。
    pub fn service(&self) -> Service {
        self.service.clone()
    }

    /// 停止 HTTP 服务并等待线程退出。
    pub fn stop(&mut self) -> Result<(), String> {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(join) = self.join.take() {
            join.join()
                .map_err(|_| "HTTP 服务线程异常退出".to_string())?;
        }
        Ok(())
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
