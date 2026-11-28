fn main() {
    let path = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            eprintln!("用法: wxmsg-video <本地视频路径>");
            std::process::exit(1);
        }
    };

    if let Err(error) = wxmsg::inject() {
        eprintln!("inject 失败: {error}");
        std::process::exit(1);
    }

    let ticket = match wxmsg::send_video("filehelper", path.as_str()) {
        Ok(ticket) => ticket,
        Err(error) => {
            eprintln!("send_video 失败: {error}");
            let _ = wxmsg::unload();
            std::process::exit(1);
        }
    };

    println!("视频已入队: {path}");
    match ticket.wait() {
        Ok(status0) => println!("视频发送 ACK: status0=0x{status0:02X}"),
        Err(error) => eprintln!("视频发送确认失败: {error}"),
    }

    if let Err(error) = wxmsg::unload() {
        eprintln!("unload 失败: {error}");
        std::process::exit(1);
    }
}
