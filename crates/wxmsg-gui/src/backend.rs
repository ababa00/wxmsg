//! GUI 的平台后端。
//!
//! Windows 使用真实的 wxmsg-http/wxmsg 注入实现；macOS 只用于查看 GUI，
//! 提供同形状的空实现，让界面可以正常打开和展示。

#[cfg(windows)]
#[allow(unused_imports)]
pub use wxmsg_http::{Config, HttpServer, MessageRecord, Service, ServiceStatus};

/// 当前是否为真实注入平台。
pub const IS_WINDOWS: bool = cfg!(windows);

#[cfg(not(windows))]
mod stub {
    use serde::Serialize;
    use std::net::{SocketAddr, ToSocketAddrs};

    #[derive(Clone, Debug)]
    #[allow(dead_code)]
    pub struct Config {
        pub host: String,
        pub port: u16,
        pub token: Option<String>,
        pub callback_urls: Vec<String>,
    }

    #[derive(Clone, Copy, Debug, Default, Serialize)]
    pub struct ServiceStatus {
        pub injected: bool,
        pub listening: bool,
        pub queued: usize,
        pub callbacks: usize,
    }

    #[derive(Clone, Debug, Serialize)]
    #[allow(dead_code)]
    pub struct MessageRecord {
        pub seq: u64,
        pub msg_type: i32,
        pub timestamp: u64,
        pub msg_id: u64,
        pub from: String,
        pub content: String,
    }

    #[derive(Clone)]
    pub struct Service;

    impl Service {
        fn unsupported<T>(&self) -> Result<T, String> {
            Err("当前平台仅用于查看 GUI，注入和监听仅在 Windows 上可用".to_string())
        }

        pub fn inject(&self) -> Result<(), String> {
            self.unsupported()
        }

        pub fn unload(&self) -> Result<(), String> {
            self.unsupported()
        }

        pub fn start_listen(&self) -> Result<(), String> {
            self.unsupported()
        }

        pub fn stop_listen(&self) -> Result<(), String> {
            self.unsupported()
        }

        pub fn status(&self) -> ServiceStatus {
            ServiceStatus::default()
        }

        pub fn recent_messages(&self, _limit: usize) -> Vec<MessageRecord> {
            Vec::new()
        }
    }

    pub struct HttpServer {
        addr: SocketAddr,
    }

    impl HttpServer {
        pub fn start(config: Config) -> Result<Self, String> {
            let host = if config.host.trim().is_empty() {
                "127.0.0.1"
            } else {
                config.host.trim()
            };
            let addr = format!("{host}:{}", config.port)
                .to_socket_addrs()
                .map_err(|error| format!("解析监听地址失败: {error}"))?
                .next()
                .ok_or_else(|| "监听地址没有可用 IP".to_string())?;
            Ok(Self { addr })
        }

        pub fn addr(&self) -> SocketAddr {
            self.addr
        }

        pub fn service(&self) -> Service {
            Service
        }

        pub fn stop(&mut self) -> Result<(), String> {
            Ok(())
        }
    }
}

#[cfg(not(windows))]
#[allow(unused_imports)]
pub use stub::{Config, HttpServer, MessageRecord, Service, ServiceStatus};
