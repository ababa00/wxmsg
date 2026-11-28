# wxmsg

微信 4.2.0.53 的消息收发库，提供桌面程序和 Rust 依赖两种使用方式。

## 使用方式一：桌面程序

1. 打开 [Releases](https://github.com/zhuweiyou/wxmsg/releases)，下载最新的 `wxmsg-windows.zip`。
2. 解压后确认 `wxmsg-gui.exe` 和 `wxmsg_hook.dll` 在同一目录。Windows 10/11 通常已内置 WebView2 Runtime。
3. 建议以管理员身份运行 `wxmsg-gui.exe`（需要与微信同权限）。
4. 在界面中配置 HTTP 端口、Token 和消息回调地址，然后点击“启动服务”和“注入”。回调地址可以添加多条，启用的都会收到通知且互不影响。

程序会自动读写同目录的 `config.toml`，下次打开保持上次配置；也可以直接手动编辑该文件，效果等价。

macOS 可以打开桌面程序查看界面效果，但由于目标微信为 Windows 版本，注入和监听不可用，这是预期行为。

## 使用方式二：作为 Rust 依赖

```toml
[dependencies]
wxmsg = { git = "https://github.com/zhuweiyou/wxmsg", package = "wxmsg" }
```

```rust
use std::thread;

fn main() -> Result<(), String> {
    wxmsg::inject()?;

    let subscription = wxmsg::on_msg()?;
    thread::spawn(move || {
        while let Ok(message) = subscription.recv() {
            println!("{}: {}", message.from, message.content);
        }
    });

    let ticket = wxmsg::send_text("filehelper", "hello")?;
    ticket.wait()?;

    wxmsg::unload()?;
    Ok(())
}
```

发送本地图片和视频：

```rust
let ticket = wxmsg::send_image("filehelper", r"C:\Users\me\Desktop\1.png")?;
ticket.wait()?;

let ticket = wxmsg::send_video("filehelper", r"C:\Users\me\Desktop\1.mp4")?;
ticket.wait()?;
```

使用前请确保已启动并登录微信 4.2.0.53，调用进程与微信权限一致；图片和视频只支持本机存在的本地文件路径。运行时需要把 `wxmsg_hook.dll` 放在程序目录，或通过环境变量 `WXMSG_HOOK_DLL` 指定。
