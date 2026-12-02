//! GUI 配置文件读写。
//!
//! GUI 修改后立即写回，用户也可以直接编辑文件，下次启动会重新读取。

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// 默认插件工作目录（自用环境；配置里可覆盖）。
pub const DEFAULT_PLUGIN_DIR: &str = r"C:\Users\EDY\Documents\ao\dapan-heatmap";

/// 一个插件回调地址。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CallbackConfig {
    pub url: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_enabled() -> bool {
    true
}

/// 一个插件配置（白名单 + 指令 + 开关）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginConfig {
    /// 插件名，如 `dapan-heatmap`。
    pub name: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// 触发白名单：只有来自这些用户/群（`from` 字段）的消息才触发插件。
    #[serde(default)]
    pub whitelist: Vec<String>,
    /// 指令列表：消息内容等于指令，或以「指令 + 空格」开头即命中。
    #[serde(default)]
    pub commands: Vec<String>,
    /// 插件工作目录（如 dapan-heatmap 项目根），空则使用内置默认。
    #[serde(default)]
    pub dir: String,
    /// 执行入口（程序 + 参数），如 `["node","dapan.js"]`；空则默认 node dapan.js。
    #[serde(default)]
    pub entry: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub token: String,
    /// 本账号自己的 wxid，用于归一「自己发出的私聊/群消息」会话（可留空）。
    pub self_wxid: String,
    pub callbacks: Vec<CallbackConfig>,
    pub plugins: Vec<PluginConfig>,
    pub auto_inject: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 9999,
            token: String::new(),
            self_wxid: String::new(),
            callbacks: Vec::new(),
            plugins: Vec::new(),
            auto_inject: false,
        }
    }
}

impl AppConfig {
    /// 读取配置文件；文件不存在或为空时返回默认配置。
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) if text.trim().is_empty() => Ok(Self::default()),
            Ok(text) => toml::from_str(&text)
                .map_err(|error| format!("配置文件 {} 解析失败: {error}", path.display())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("读取配置文件 {} 失败: {error}", path.display())),
        }
    }

    /// 写回配置文件，保持 JSON 可读性。
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text =
            toml::to_string_pretty(self).map_err(|error| format!("序列化配置失败: {error}"))?;
        fs::write(path, format!("{text}\n"))
            .map_err(|error| format!("写入配置文件 {} 失败: {error}", path.display()))
    }

    /// 有效回调地址（启用 + 非空 + 去重）。
    pub fn effective_callback_urls(&self) -> Vec<String> {
        let mut urls = Vec::new();
        for callback in &self.callbacks {
            let url = callback.url.trim();
            if callback.enabled && !url.is_empty() && !urls.iter().any(|item| item == url) {
                urls.push(url.to_string());
            }
        }
        urls
    }

    /// 有效 token（空串视为无鉴权）。
    pub fn effective_token(&self) -> Option<String> {
        let token = self.token.trim();
        (!token.is_empty()).then(|| token.to_string())
    }

    /// 转换为 wxmsg-http 的运行参数，不在这里做文件 I/O。
    pub fn to_http_config(&self) -> crate::backend::Config {
        let host = if self.host.trim().is_empty() {
            "127.0.0.1".to_string()
        } else {
            self.host.trim().to_string()
        };
        crate::backend::Config {
            host,
            port: self.port,
            token: self.effective_token(),
            callback_urls: self.effective_callback_urls(),
            self_wxid: self.self_wxid.trim().to_string(),
        }
    }

    /// 转换为插件运行时规则；`dir` 为空时使用默认工作目录。
    pub fn to_plugin_rules(&self) -> Vec<crate::backend::PluginRule> {
        self.plugins
            .iter()
            .map(|plugin| crate::backend::PluginRule {
                name: plugin.name.clone(),
                enabled: plugin.enabled,
                whitelist: plugin.whitelist.clone(),
                commands: plugin.commands.clone(),
                dir: if plugin.dir.trim().is_empty() {
                    DEFAULT_PLUGIN_DIR.to_string()
                } else {
                    plugin.dir.trim().to_string()
                },
                entry: if plugin.entry.is_empty() {
                    vec!["node".to_string(), "dapan.js".to_string()]
                } else {
                    plugin.entry.clone()
                },
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_matches_file_defaults() {
        let config = AppConfig::default();
        assert_eq!(config.host, "127.0.0.1");
        assert_eq!(config.port, 9999);
        assert!(config.token.is_empty());
        assert!(config.callbacks.is_empty());
        assert!(!config.auto_inject);
    }

    #[test]
    fn missing_file_uses_defaults() {
        let path = std::env::temp_dir().join(format!(
            "wxmsg-gui-missing-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let config = AppConfig::load(&path).expect("缺失文件应使用默认值");
        assert_eq!(config.port, 9999);
    }

    #[test]
    fn config_roundtrip_persists_callbacks() {
        let path = std::env::temp_dir().join(format!(
            "wxmsg-gui-roundtrip-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let config = AppConfig {
            host: "0.0.0.0".to_string(),
            port: 10086,
            token: "secret".to_string(),
            callbacks: vec![
                CallbackConfig {
                    url: "http://127.0.0.1:8080/msg".to_string(),
                    enabled: true,
                },
                CallbackConfig {
                    url: "http://127.0.0.1:8081/msg".to_string(),
                    enabled: false,
                },
            ],
            plugins: Vec::new(),
            self_wxid: "wxid_test".to_string(),
            auto_inject: true,
        };
        config.save(&path).expect("配置应写入成功");
        let loaded = AppConfig::load(&path).expect("配置应读取成功");
        assert_eq!(loaded.host, "0.0.0.0");
        assert_eq!(loaded.port, 10086);
        assert_eq!(loaded.token, "secret");
        assert_eq!(loaded.callbacks.len(), 2);
        assert!(loaded.callbacks[0].enabled);
        assert!(!loaded.callbacks[1].enabled);
        let http_config = loaded.to_http_config();
        assert_eq!(
            http_config.callback_urls,
            vec!["http://127.0.0.1:8080/msg".to_string()]
        );
        let _ = fs::remove_file(path);
    }
}
