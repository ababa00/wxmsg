fn main() {
    if let Err(error) = wxmsg::inject() {
        eprintln!("inject 失败: {error}");
        std::process::exit(1);
    }

    // 两条中文消息，长度都超过 15 字节，会走 std::string 的堆分配路径。
    // 先连续拿到两个 ticket，不等待第一条就发第二条；最后再逐个 wait。
    let first = match wxmsg::send_text("filehelper", "你好，这是第一条中文消息。") {
        Ok(ticket) => ticket,
        Err(error) => {
            eprintln!("send_text 第一条失败: {error}");
            let _ = wxmsg::unload();
            std::process::exit(1);
        }
    };
    let second = match wxmsg::send_text(
        "filehelper",
        "第二条：中文、标点、数字 123，应该都能正常显示。",
    ) {
        Ok(ticket) => ticket,
        Err(error) => {
            eprintln!("send_text 第二条失败: {error}");
            let _ = first.wait();
            let _ = wxmsg::unload();
            std::process::exit(1);
        }
    };

    if let Err(error) = first.wait() {
        eprintln!("第一条发送确认失败: {error}");
    }
    if let Err(error) = second.wait() {
        eprintln!("第二条发送确认失败: {error}");
    }

    if let Err(error) = wxmsg::unload() {
        eprintln!("unload 失败: {error}");
        std::process::exit(1);
    }
}
