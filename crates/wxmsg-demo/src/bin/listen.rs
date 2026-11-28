use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(60);

    if let Err(error) = wxmsg::inject() {
        eprintln!("inject 失败: {error}");
        std::process::exit(1);
    }

    // 每个订阅有独立队列，互不影响；由调用方自己决定怎么消费。
    let first = match wxmsg::on_msg() {
        Ok(subscription) => subscription,
        Err(error) => {
            eprintln!("on_msg 监听A 失败: {error}");
            let _ = wxmsg::unload();
            std::process::exit(1);
        }
    };
    let second = match wxmsg::on_msg() {
        Ok(subscription) => subscription,
        Err(error) => {
            eprintln!("on_msg 监听B 失败: {error}");
            let _ = wxmsg::unload();
            std::process::exit(1);
        }
    };
    println!("监听已注册: A={}, B={}", first.id(), second.id());

    // 监听 B 放到独立线程消费，主线程消费监听 A。
    let second_thread = std::thread::spawn(move || {
        while let Ok(message) = second.recv() {
            println!(
                "[监听B] type={} from={} content={}",
                message.msg_type, message.from, message.content
            );
        }
    });

    println!("监听 {seconds} 秒，请给这个微信发一条消息...");
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        match first.recv_timeout(remaining) {
            Ok(message) => println!(
                "[监听A] type={} msg_id={} from={} content={}",
                message.msg_type, message.msg_id, message.from, message.content
            ),
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Err(error) = wxmsg::unload() {
        eprintln!("unload 失败: {error}");
        std::process::exit(1);
    }
    let _ = second_thread.join();
}
