//! wxmsg 的 JSON HTTP 包装服务。
//!
//! 使用 axum + tokio 提供 HTTP API，把 `wxmsg` 的注入、发送、监听能力
//! 暴露给 Python/Node/Go 等语言调用。

mod callback;
mod server;

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;

/// 服务启动参数。
#[derive(Clone, Debug)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub token: Option<String>,
    pub callback_url: Option<String>,
    pub auto_inject: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: default_host(),
            port: default_port(),
            token: None,
            callback_url: None,
            auto_inject: false,
        }
    }
}

/// 命令行覆盖项，优先级高于配置文件。
#[derive(Clone, Debug, Default)]
pub struct ConfigOverrides {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub token: Option<String>,
    pub callback_url: Option<String>,
    pub auto_inject: bool,
}

/// 配置文件结构。缺省字段使用默认值，`""` 表示空 token / 不回调。
#[derive(Debug, Deserialize)]
#[serde(default)]
struct ConfigFile {
    host: String,
    port: u16,
    token: String,
    callback_url: String,
    auto_inject: bool,
}

impl Default for ConfigFile {
    fn default() -> Self {
        Self {
            host: default_host(),
            port: default_port(),
            token: String::new(),
            callback_url: String::new(),
            auto_inject: false,
        }
    }
}

impl Config {
    /// 读取配置文件并应用命令行覆盖。文件不存在时使用默认值并打印提示。
    pub fn load(path: &Path, overrides: ConfigOverrides) -> Result<Self, String> {
        let file = load_config_file(path)?;
        let mut config = match file {
            Some(file) => Self {
                host: if file.host.trim().is_empty() {
                    default_host()
                } else {
                    file.host
                },
                port: file.port,
                token: normalize_optional(file.token),
                callback_url: normalize_optional(file.callback_url),
                auto_inject: file.auto_inject,
            },
            None => Self::default(),
        };

        if let Some(host) = overrides.host {
            if !host.trim().is_empty() {
                config.host = host;
            }
        }
        if let Some(port) = overrides.port {
            config.port = port;
        }
        if let Some(token) = overrides.token {
            config.token = normalize_optional(token);
        }
        if let Some(callback_url) = overrides.callback_url {
            config.callback_url = normalize_optional(callback_url);
        }
        if overrides.auto_inject {
            config.auto_inject = true;
        }
        Ok(config)
    }
}

fn load_config_file(path: &Path) -> Result<Option<ConfigFile>, String> {
    match fs::read_to_string(path) {
        Ok(text) => {
            if text.trim().is_empty() {
                return Ok(Some(ConfigFile::default()));
            }
            serde_json::from_str(&text)
                .map(Some)
                .map_err(|error| format!("配置文件 {} 解析失败: {error}", path.display()))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            println!(
                "[wxmsg-http] 配置文件 {} 不存在，使用默认配置",
                path.display()
            );
            Ok(None)
        }
        Err(error) => Err(format!("读取配置文件 {} 失败: {error}", path.display())),
    }
}

fn normalize_optional(value: String) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn default_host() -> String {
    "127.0.0.1".to_string()
}

fn default_port() -> u16 {
    9999
}

/// 启动 HTTP 服务，直到进程退出。
pub fn run(config: Config) -> Result<(), String> {
    let callback_url = config.callback_url.as_deref().and_then(|url| {
        if url.starts_with("http://") {
            Some(url.to_string())
        } else {
            eprintln!("[wxmsg-http] 消息回调只支持 http://，已跳过: {url}");
            None
        }
    });
    let state = Arc::new(server::AppState::new(
        config.token.clone(),
        callback_url.clone(),
    ));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("创建 tokio 运行时失败: {error}"))?;

    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind((config.host.as_str(), config.port))
            .await
            .map_err(|error| format!("监听 {}:{} 失败: {error}", config.host, config.port))?;

        println!("[wxmsg-http] 监听 http://{}:{}", config.host, config.port);
        if config.token.is_some() {
            println!("[wxmsg-http] token 鉴权已启用");
        }
        if let Some(url) = &callback_url {
            println!("[wxmsg-http] 消息回调已启用: {url}");
        }

        if config.auto_inject {
            let state = state.clone();
            tokio::spawn(async move {
                match tokio::task::spawn_blocking(move || state.inject()).await {
                    Ok(Ok(())) => println!("[wxmsg-http] 自动注入成功，消息监听已注册"),
                    Ok(Err(error)) => eprintln!(
                        "[wxmsg-http] 自动注入失败（服务继续运行）: {}",
                        error.message
                    ),
                    Err(error) => {
                        eprintln!("[wxmsg-http] 自动注入任务失败（服务继续运行）: {error}")
                    }
                }
            });
        }

        let app = server::build_router(state);
        axum::serve(listener, app)
            .await
            .map_err(|error| format!("HTTP 服务异常: {error}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_file_defaults_are_9999_and_empty_callback() {
        let file: ConfigFile = serde_json::from_str("{}").expect("空对象应解析成功");
        assert_eq!(file.host, "127.0.0.1");
        assert_eq!(file.port, 9999);
        assert!(file.token.is_empty());
        assert!(file.callback_url.is_empty());
        assert!(!file.auto_inject);
    }

    #[test]
    fn config_file_accepts_callback_and_port() {
        let file: ConfigFile =
            serde_json::from_str(r#"{"port":9999,"callback_url":"http://127.0.0.1:8080/msg"}"#)
                .expect("配置应解析成功");
        assert_eq!(file.port, 9999);
        assert_eq!(file.callback_url, "http://127.0.0.1:8080/msg");
    }

    #[test]
    fn normalize_optional_trims_empty_strings() {
        assert_eq!(normalize_optional("  ".to_string()), None);
        assert_eq!(
            normalize_optional(" secret ".to_string()),
            Some("secret".to_string())
        );
    }

    #[test]
    fn missing_config_file_uses_defaults() {
        let path = std::env::temp_dir().join(format!(
            "wxmsg-http-missing-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let config = Config::load(&path, ConfigOverrides::default()).expect("缺失文件应使用默认值");
        assert_eq!(config.host, "127.0.0.1");
        assert_eq!(config.port, 9999);
        assert!(config.token.is_none());
        assert!(config.callback_url.is_none());
        assert!(!config.auto_inject);
    }
}
