use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

fn main() {
    let self_wxid = match std::env::args().nth(1) {
        Some(wxid) => wxid,
        None => {
            eprintln!("用法: wxmsg-reply <当前登录wxid> [目标wxid=filehelper] [匹配文本=hello]");
            std::process::exit(1);
        }
    };
    let to_wxid = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "filehelper".to_string());
    let needle = std::env::args()
        .nth(3)
        .unwrap_or_else(|| "hello".to_string());

    if let Err(error) = wxmsg::inject() {
        eprintln!("inject 失败: {error}");
        std::process::exit(1);
    }

    let subscription = match wxmsg::on_msg() {
        Ok(subscription) => subscription,
        Err(error) => {
            eprintln!("on_msg 失败: {error}");
            let _ = wxmsg::unload();
            std::process::exit(1);
        }
    };
    let needle_lower = needle.to_lowercase();

    println!("已监听，等待包含“{needle}”的消息，回复到 {to_wxid}");
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        match subscription.recv_timeout(remaining) {
            Ok(message) => {
                println!(
                    "收到: msg_id={} from={} content={}",
                    message.msg_id, message.from, message.content
                );
                if !message.content.to_lowercase().contains(&needle_lower) {
                    continue;
                }
                match wxmsg::send_refer_text(&message, &self_wxid, &to_wxid, "world") {
                    Ok(ticket) => match ticket.wait() {
                        Ok(status0) => println!("引用回复 ACK: status0=0x{status0:02X}"),
                        Err(error) => eprintln!("引用回复失败: {error}"),
                    },
                    Err(error) => eprintln!("send_refer_text 失败: {error}"),
                }
                break;
            }
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Err(error) = wxmsg::unload() {
        eprintln!("unload 失败: {error}");
        std::process::exit(1);
    }
}
