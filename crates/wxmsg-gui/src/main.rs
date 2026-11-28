//! wxmsg 桌面程序：内置 HTML/CSS（Bootstrap）界面的 WebView 外壳。
//!
//! 配置由 `config.rs` 读写，Windows 通过 `wxmsg-http` 控制真实 Hook；
//! 其他平台使用预览后端，只展示界面。

mod backend;
mod config;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use config::AppConfig;
use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::{WebView, WebViewBuilder};

const CONFIG_FILE: &str = "config.toml";
type WebViewSlot = Rc<RefCell<Option<WebView>>>;

struct WebApp {
    config_path: PathBuf,
    config: AppConfig,
    server: Option<backend::HttpServer>,
    service: Option<backend::Service>,
    status: backend::ServiceStatus,
    log: String,
}

impl WebApp {
    fn new() -> Self {
        let config_path = default_config_path();
        let mut log = String::new();
        let config = match AppConfig::load(&config_path) {
            Ok(config) => config,
            Err(error) => {
                log.push_str(&format!("[配置] {error}\n"));
                AppConfig::default()
            }
        };
        let mut app = Self {
            config_path,
            config,
            server: None,
            service: None,
            status: backend::ServiceStatus::default(),
            log,
        };
        app.log_line(format!("配置文件: {}", app.config_path.display()));
        if !app.config_path.exists() {
            if let Err(error) = app.config.save(&app.config_path) {
                app.log_line(format!("初始化配置失败: {error}"));
            }
        }
        if let Err(error) = app.start_server() {
            app.log_line(format!("HTTP 服务启动失败: {error}"));
        }
        app
    }

    fn log_line(&mut self, line: impl AsRef<str>) {
        if !self.log.is_empty() && !self.log.ends_with('\n') {
            self.log.push('\n');
        }
        self.log.push_str(line.as_ref());
        self.log.push('\n');
        if self.log.len() > 200_000 {
            let keep_from = self.log.len() - 100_000;
            self.log = self.log[keep_from..].to_string();
        }
    }

    fn refresh_status(&mut self) {
        if let Some(service) = &self.service {
            self.status = service.status();
        }
    }

    fn start_server(&mut self) -> Result<(), String> {
        if self.server.is_some() {
            return Err("HTTP 服务已在运行".to_string());
        }
        let server = backend::HttpServer::start(self.config.to_http_config())?;
        let addr = server.addr();
        let service = server.service();
        self.status = service.status();
        self.server = Some(server);
        self.service = Some(service.clone());
        self.log_line(format!("HTTP 服务已启动: http://{addr}"));

        if self.config.auto_inject {
            if let Err(error) = service.inject().and_then(|_| service.start_listen()) {
                self.log_line(format!("自动注入失败: {error}"));
                return Err(format!("自动注入失败: {error}"));
            }
            self.log_line("自动注入并开始监听");
        }
        Ok(())
    }

    fn stop_server(&mut self) -> Result<(), String> {
        if let Some(service) = self.service.take() {
            if backend::IS_WINDOWS {
                let _ = service.unload();
            }
        }
        if let Some(mut server) = self.server.take() {
            server.stop()?;
            self.status = backend::ServiceStatus::default();
            self.log_line("HTTP 服务已停止");
            Ok(())
        } else {
            Err("HTTP 服务未运行".to_string())
        }
    }

    fn with_service<F>(&mut self, action: F) -> Result<(), String>
    where
        F: FnOnce(&backend::Service) -> Result<(), String>,
    {
        let Some(service) = self.service.clone() else {
            return Err("请先启动 HTTP 服务".to_string());
        };
        let result = action(&service);
        self.refresh_status();
        match &result {
            Ok(()) => {}
            Err(error) => self.log_line(format!("操作失败: {error}")),
        }
        result
    }

    fn handle_command(&mut self, command: &str, payload: &Value) -> Option<(String, String)> {
        let result: Result<&str, String> = match command {
            "sync" | "get_state" => Ok(""),
            "start_server" => self.start_server().map(|_| "服务已启动"),
            "stop_server" => self.stop_server().map(|_| "服务已停止"),
            "save_config" => {
                let Some(config) = payload.get("config") else {
                    return Some(("danger".to_string(), "缺少配置内容".to_string()));
                };
                match serde_json::from_value::<AppConfig>(config.clone()) {
                    Ok(config) => {
                        if let Err(error) = config.save(&self.config_path) {
                            Err(error)
                        } else {
                            self.config = config;
                            self.log_line(format!("配置已保存: {}", self.config_path.display()));
                            Ok("配置已保存")
                        }
                    }
                    Err(error) => Err(format!("配置格式无效: {error}")),
                }
            }
            "inject" => self
                .with_service(|service| service.inject().and_then(|_| service.start_listen()))
                .map(|_| "注入成功，已开始监听"),
            "unload" => self
                .with_service(|service| service.unload())
                .map(|_| "卸载成功"),
            "listen" => self
                .with_service(|service| service.start_listen())
                .map(|_| "已开始监听"),
            "unlisten" => self
                .with_service(|service| service.stop_listen())
                .map(|_| "已取消监听"),
            other => Err(format!("未知命令: {other}")),
        };

        match result {
            Ok(message) if !message.is_empty() => {
                Some(("success".to_string(), message.to_string()))
            }
            Ok(_) => None,
            Err(error) => Some(("danger".to_string(), error)),
        }
    }

    fn snapshot(&mut self, notice: Option<(String, String)>) -> Value {
        self.refresh_status();
        let messages = self
            .service
            .as_ref()
            .map(|service| service.recent_messages(100))
            .unwrap_or_default();
        let notice = notice.map(|(level, text)| json!({"level": level, "text": text}));
        json!({
            "type": "state",
            "config": self.config,
            "status": self.status,
            "messages": messages,
            "server_running": self.server.is_some(),
            "log": self.log,
            "notice": notice,
        })
    }
}

impl Drop for WebApp {
    fn drop(&mut self) {
        if let Some(service) = self.service.take() {
            if backend::IS_WINDOWS {
                let _ = service.unload();
            }
        }
        if let Some(mut server) = self.server.take() {
            let _ = server.stop();
        }
    }
}

fn send_state(app: &Rc<RefCell<WebApp>>, slot: &WebViewSlot, notice: Option<(String, String)>) {
    let value = {
        let mut app = app.borrow_mut();
        app.snapshot(notice)
    };
    let Ok(serialized) = serde_json::to_string(&value) else {
        return;
    };
    let serialized = serialized.replace("</", "<\\/");
    if let Some(webview) = slot.borrow().as_ref() {
        let _ = webview.evaluate_script(&format!("window.onNative({serialized});"));
    }
}

fn handle_ipc(app: &Rc<RefCell<WebApp>>, slot: &WebViewSlot, body: &str) {
    let value: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(error) => {
            send_state(
                app,
                slot,
                Some(("danger".to_string(), format!("命令 JSON 无效: {error}"))),
            );
            return;
        }
    };
    let command = value.get("cmd").and_then(Value::as_str).unwrap_or_default();
    let notice = {
        let mut app = app.borrow_mut();
        app.handle_command(command, &value)
    };
    send_state(app, slot, notice);
}

fn default_config_path() -> PathBuf {
    if let Some(path) = std::env::var_os("WXMSG_CONFIG") {
        return PathBuf::from(path);
    }
    let current = PathBuf::from(CONFIG_FILE);
    if current.exists() {
        return current;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join(CONFIG_FILE);
        }
    }
    current
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("wxmsg")
        .with_inner_size(LogicalSize::new(980.0, 700.0))
        .with_min_inner_size(LogicalSize::new(860.0, 600.0))
        .build(&event_loop)?;

    let app = Rc::new(RefCell::new(WebApp::new()));
    let slot: WebViewSlot = Rc::new(RefCell::new(None));
    let initial = {
        let mut app = app.borrow_mut();
        app.snapshot(None)
    };
    let initial_json = serde_json::to_string(&initial)?.replace("</", "<\\/");
    let html = include_str!("ui/index.html")
        .replace("__BOOTSTRAP_CSS__", include_str!("ui/bootstrap.min.css"))
        .replace("__INITIAL_STATE__", &initial_json);

    let app_for_ipc = app.clone();
    let slot_for_ipc = slot.clone();
    let webview = WebViewBuilder::new()
        .with_html(html)
        .with_ipc_handler(move |request| {
            handle_ipc(&app_for_ipc, &slot_for_ipc, request.body());
        })
        .build(&window)?;
    *slot.borrow_mut() = Some(webview);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
        let _ = &window;
    });
}
