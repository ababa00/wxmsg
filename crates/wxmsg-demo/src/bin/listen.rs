use std::time::Duration;

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(60);

    if let Err(error) = wxmsg::inject() {
        eprintln!("inject 失败: {error}");
        std::process::exit(1);
    }

    // 可以注册多个监听，每个监听都会收到同一条消息。
    let first = wxmsg::on_msg(|message| {
        println!(
            "[监听A] type={} msg_id={} from={} content={}",
            message.msg_type, message.msg_id, message.from, message.content
        );
    });
    let second = wxmsg::on_msg(|message| {
        println!(
            "[监听B] type={} from={} content={}",
            message.msg_type, message.from, message.content
        );
    });

    match (first, second) {
        (Ok(first), Ok(second)) => {
            println!("监听已注册: A={first}, B={second}");
        }
        (first, second) => {
            eprintln!("on_msg 失败: {first:?} {second:?}");
            let _ = wxmsg::unload();
            std::process::exit(1);
        }
    }

    println!("监听 {seconds} 秒，请给这个微信发一条消息...");
    std::thread::sleep(Duration::from_secs(seconds));

    if let Err(error) = wxmsg::unload() {
        eprintln!("unload 失败: {error}");
        std::process::exit(1);
    }
}
