//! 插件引擎：把「插件」抽象成外部可执行程序，框架只负责调度。
//!
//! 设计目标（可扩展、语言无关）：
//!   * 每个插件是独立目录 + 一个入口程序（`entry`），可以是 node / python / go /
//!     exe / bat 等任意可执行；框架不关心插件用什么语言，只按约定调用。
//!   * 框架负责：白名单匹配、指令匹配、防重入、异步执行、解析插件输出并回发。
//!   * 插件负责：解析自己的指令参数、生成结果（比如出图、占位锁、缓存），
//!     并通过 stdout 最后一行 JSON 返回结果：
//!         {"image": "C:\\path\\a.png"}   → 框架回发图片
//!         {"text": "..."}                → 框架回发文字
//!         （空输出）                     → 框架不回发（例如占位锁命中）
//!
//! 调用约定（框架 → 插件）：
//!     <entry[0]> <entry[1..]> <from> <content>
//!   其中 `from` 是消息来源（群 id / wxid），`content` 是完整消息文本。

use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use crate::server::{record_event, EventLog};

/// 单个插件的运行时规则（由 GUI 配置下发，可热更新）。
#[derive(Clone, Debug)]
pub struct PluginRule {
    pub name: String,
    pub enabled: bool,
    /// 触发白名单：只有这些用户/群（消息 `from`）的才触发。
    pub whitelist: Vec<String>,
    /// 指令列表：消息内容等于指令，或以「指令 + 空格」开头即命中。
    pub commands: Vec<String>,
    /// 插件工作目录（入口程序的 cwd）。
    pub dir: String,
    /// 执行入口，例如 `["node", "dapan.js"]` 或 `["python", "main.py"]` 或 `["run.exe"]`。
    pub entry: Vec<String>,
}

/// 正在执行的插件名集合：同一插件重复触发直接忽略（防重入）。
static RUNNING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn try_acquire(name: &str) -> bool {
    let mut guard = match RUNNING.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard
        .get_or_insert_with(HashSet::new)
        .insert(name.to_string())
}

fn release(name: &str) {
    let mut guard = match RUNNING.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some(set) = guard.as_mut() {
        set.remove(name);
    }
}

/// 判断消息是否命中某个启用插件（白名单 + 指令前缀匹配，大小写不敏感）。
pub fn match_rule<'a>(
    rules: &'a [PluginRule],
    from: &str,
    content: &str,
) -> Option<&'a PluginRule> {
    let text = content.trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    rules.iter().find(|rule| {
        rule.enabled
            && rule.whitelist.iter().any(|id| id == from)
            && rule.commands.iter().any(|cmd| {
                let cmd = cmd.to_lowercase();
                text == cmd || text.starts_with(&format!("{cmd} "))
            })
    })
}

/// 异步执行插件：不阻塞消息消费线程；同插件执行期间重复触发直接忽略。
pub fn dispatch(rule: PluginRule, from: String, content: String, events: EventLog) {
    if !try_acquire(&rule.name) {
        record_event(
            &events,
            "插件",
            format!("{} 正在执行中，忽略重复触发", rule.name),
        );
        return;
    }
    std::thread::spawn(move || {
        run(&rule, &from, &content, &events);
        release(&rule.name);
    });
}

fn run(rule: &PluginRule, from: &str, content: &str, events: &EventLog) {
    if rule.entry.is_empty() {
        record_event(events, "插件失败", format!("{} 未配置执行入口", rule.name));
        return;
    }
    let dir = Path::new(&rule.dir);
    if !dir.is_dir() {
        record_event(
            events,
            "插件失败",
            format!("{} 工作目录不存在: {}", rule.name, rule.dir),
        );
        return;
    }

    record_event(
        events,
        "插件",
        format!(
            "执行 {} ← {}: {}",
            rule.name,
            clip(from, 40),
            clip(content, 60)
        ),
    );

    let mut command = Command::new(&rule.entry[0]);
    command
        .args(&rule.entry[1..])
        .arg(from)
        .arg(content)
        .current_dir(dir);
    // Windows 下隐藏子进程控制台窗口
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    match command.output() {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            handle_output(rule, from, &stdout, events);
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            record_event(
                events,
                "插件失败",
                format!(
                    "{} 退出码 {:?}: {}",
                    rule.name,
                    out.status.code(),
                    clip(&stderr, 200)
                ),
            );
        }
        Err(err) => record_event(events, "插件失败", format!("{} 启动失败: {err}", rule.name)),
    }
}

/// 解析插件 stdout 最后一行 JSON 并回发结果。
///
/// 支持同一结果里同时返回文字和图片（多返回）：
///   {"text": "...", "image": "C:\\a.png"}        → 先发文字，再发图片
///   {"text": "...", "images": ["a.png","b.png"]} → 文字 + 多张图片
///   {"texts": ["t1","t2"], "image": "a.png"}     → 多条文字 + 图片
fn handle_output(rule: &PluginRule, from: &str, stdout: &str, events: &EventLog) {
    let line = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .next_back()
        .unwrap_or("");
    if line.is_empty() {
        // 插件未输出结果（如占位锁命中、正在生成中）——静默
        return;
    }
    match serde_json::from_str::<serde_json::Value>(line) {
        Ok(value) => {
            let mut sent_any = false;

            // 1) 文字：单个 text + 可选 texts 数组，先发文字
            if let Some(text) = value.get("text").and_then(|item| item.as_str()) {
                if !text.is_empty() {
                    send_text(from, text, events);
                    sent_any = true;
                }
            }
            if let Some(texts) = value.get("texts").and_then(|item| item.as_array()) {
                for item in texts {
                    if let Some(text) = item.as_str() {
                        if !text.is_empty() {
                            send_text(from, text, events);
                            sent_any = true;
                        }
                    }
                }
            }

            // 2) 图片：images 数组优先，其次单个 image，最后再发图片
            if let Some(images) = value.get("images").and_then(|item| item.as_array()) {
                for item in images {
                    if let Some(path) = item.as_str() {
                        send_image(from, Path::new(path), events);
                        sent_any = true;
                    }
                }
            } else if let Some(image) = value.get("image").and_then(|item| item.as_str()) {
                send_image(from, Path::new(image), events);
                sent_any = true;
            }

            if !sent_any {
                record_event(
                    events,
                    "插件",
                    format!("{} 输出缺少 text/image 字段", rule.name),
                );
            }
        }
        Err(_) => record_event(
            events,
            "插件",
            format!("{} 输出非 JSON: {}", rule.name, clip(line, 120)),
        ),
    }
}

fn send_image(to: &str, path: &Path, events: &EventLog) {
    let path_str = path.to_string_lossy().to_string();
    match wxmsg::send_image(to, &path_str) {
        Ok(ticket) => match ticket.wait() {
            Ok(_) => record_event(events, "插件", format!("图片已发送 → {to}")),
            Err(err) => record_event(events, "插件失败", format!("图片发送失败: {err}")),
        },
        Err(err) => record_event(events, "插件失败", format!("发送图片失败: {err}")),
    }
}

fn send_text(to: &str, text: impl AsRef<str>, events: &EventLog) {
    match wxmsg::send_text(to, text.as_ref()) {
        Ok(ticket) => {
            let _ = ticket.wait();
        }
        Err(err) => record_event(events, "插件失败", format!("发送文本失败: {err}")),
    }
}

fn clip(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> PluginRule {
        PluginRule {
            name: "dapan-heatmap".into(),
            enabled: true,
            whitelist: vec!["50346611094@chatroom".into()],
            commands: vec!["dp".into()],
            dir: String::new(),
            entry: vec!["node".into(), "dapan.js".into()],
        }
    }

    #[test]
    fn matches_whitelist_and_command() {
        let rules = vec![rule()];
        assert!(match_rule(&rules, "50346611094@chatroom", "dp").is_some());
        assert!(match_rule(&rules, "50346611094@chatroom", "dp /help").is_some());
        assert!(match_rule(&rules, "50346611094@chatroom", "dp kcb").is_some());
        assert!(match_rule(&rules, "50346611094@chatroom", "  DP  ").is_some());
        // 白名单外不命中
        assert!(match_rule(&rules, "wxid_other", "dp").is_none());
        // 非指令不命中
        assert!(match_rule(&rules, "50346611094@chatroom", "hello").is_none());
        assert!(match_rule(&rules, "50346611094@chatroom", "dpk").is_none());
    }

    #[test]
    fn disabled_rule_never_matches() {
        let mut disabled = rule();
        disabled.enabled = false;
        assert!(match_rule(&[disabled], "50346611094@chatroom", "dp").is_none());
    }

    #[test]
    fn running_guard_prevents_reentry() {
        assert!(try_acquire("guard-test-unique"));
        assert!(!try_acquire("guard-test-unique"));
        release("guard-test-unique");
        assert!(try_acquire("guard-test-unique"));
        release("guard-test-unique");
    }
}
