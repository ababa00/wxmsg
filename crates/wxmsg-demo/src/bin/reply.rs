use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

fn main() {
    let self_wxid = match std::env::args().nth(1) {
        Some(wxid) => wxid,
        None => {
            eprintln!("用法: wxmsg-reply <当前登录wxid> [目标wxid=filehelper] [匹配文本=hello]");
            std::process::exit(1);
        }
    };
    let to_wxid = std::env::args().nth(2).unwrap_or_else(|| "filehelper".to_string());
    let needle = std::env::args().nth(3).unwrap_or_else(|| "hello".to_string());

    if let Err(error) = wxmsg::inject() {
        eprintln!("inject 失败: {error}");
        std::process::exit(1);
    }

    let (done_tx, done_rx) = mpsc::channel::<()>();
    let replied = Arc::new(AtomicBool::new(false));
    let needle_lower = needle.to_lowercase();
    let to_wxid_for_cb = to_wxid.clone();

    if let Err(error) = wxmsg::on_msg(move |message| {
        println!(
            "收到: msg_id={} from={} content={}",
            message.msg_id, message.from, message.content
        );
        if replied.load(Ordering::SeqCst) {
            return;
        }
        if !message.content.to_lowercase().contains(&needle_lower) {
            return;
        }
        replied.store(true, Ordering::SeqCst);
        match wxmsg::reply_text(&message, &self_wxid, &to_wxid_for_cb, "world") {
            Ok(ticket) => match ticket.wait() {
                Ok(status0) => println!("引用回复 ACK: status0=0x{status0:02X}"),
                Err(error) => eprintln!("引用回复失败: {error}"),
            },
            Err(error) => eprintln!("reply_text 失败: {error}"),
        }
        let _ = done_tx.send(());
    }) {
        eprintln!("on_msg 失败: {error}");
        let _ = wxmsg::unload();
        std::process::exit(1);
    }

    println!("已监听，等待包含“{needle}”的消息，回复到 {to_wxid}");
    let _ = done_rx.recv_timeout(Duration::from_secs(90));

    if let Err(error) = wxmsg::unload() {
        eprintln!("unload 失败: {error}");
        std::process::exit(1);
    }
}
