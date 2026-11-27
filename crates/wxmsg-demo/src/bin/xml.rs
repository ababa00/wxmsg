fn main() {
    let xml_path = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            eprintln!("用法: wxmsg-xml <appmsg.xml> [wxid]");
            std::process::exit(1);
        }
    };
    let wxid = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "filehelper".to_string());
    let xml = match std::fs::read_to_string(&xml_path) {
        Ok(xml) => xml,
        Err(error) => {
            eprintln!("读取 XML 失败: {error}");
            std::process::exit(1);
        }
    };

    if let Err(error) = wxmsg::inject() {
        eprintln!("inject 失败: {error}");
        std::process::exit(1);
    }

    let ticket = match wxmsg::send_xml(&wxid, &xml) {
        Ok(ticket) => ticket,
        Err(error) => {
            eprintln!("send_xml 失败: {error}");
            let _ = wxmsg::unload();
            std::process::exit(1);
        }
    };

    println!("XML 已入队: {} -> {wxid}", xml_path);
    match ticket.wait() {
        Ok(status0) => println!("XML 发送 ACK: status0=0x{status0:02X}"),
        Err(error) => eprintln!("XML 发送确认失败: {error}"),
    }

    if let Err(error) = wxmsg::unload() {
        eprintln!("unload 失败: {error}");
        std::process::exit(1);
    }
}
