# wxmsg

微信 4.2.0.53 的最简消息收发库。没有 HTTP，消息不走文件，宿主和
注入 DLL 通过命名管道通信。

```rust
wxmsg::inject()?;

// 每个监听有独立线程 + 有界队列，慢监听不会影响其他监听。
let id = wxmsg::on_msg(|message| {
    println!("{}: {}", message.from, message.content);
})?;

// send_text 立即返回 ticket；不 wait 就是各发各的。
let first = wxmsg::send_text("filehelper", "hello")?;
let second = wxmsg::send_text("filehelper", "world")?;
first.wait()?;   // 只等这一条；要串行就发一条 wait 一条
second.wait()?;

wxmsg::unload()?;

// 可选
// wxmsg::off_msg(id);
```

图片/视频只支持**本地文件**：

```rust
let ticket = wxmsg::send_image("filehelper", r"C:\Users\me\Desktop\1.png")?;
ticket.wait()?;

let ticket = wxmsg::send_video("filehelper", r"C:\Users\me\Desktop\1.mp4")?;
ticket.wait()?;
```

路径原样交给微信，库不解析、不规范化，只检查路径是否存在。调用方负责传入
微信可访问的本地路径，建议使用绝对 Windows 路径。网络图片/base64/视频请调用方
自己下载或解码成本地文件后再发。

## 运行

```text
cargo build --release
target\release\wxmsg-demo.exe      # 发 hello
target\release\wxmsg-listen.exe    # 监听 60 秒，可传秒数
target\release\wxmsg-image.exe <本地图片路径>
target\release\wxmsg-video.exe <本地视频路径>
```

程序会在 `target\release` 找 `wxmsg_hook.dll`，也可以用环境变量
`WXMSG_HOOK_DLL` 指定。消息不落盘；只有注入用的 DLL 临时副本。

## 结构

```text
crates/wxmsg-proto  宿主 <-> DLL 的管道帧协议
crates/wxmsg        库：inject / on_msg / off_msg / send_text / send_image / send_video / unload
crates/wxmsg-hook   注入到 Weixin.exe 的 Hook DLL
crates/wxmsg-demo   文本、监听、图片示例
```

## 通信与并发

- 宿主建两个命名管道：`_send`（宿主 -> DLL）和 `_recv`（DLL -> 宿主）。
  名字由注入 DLL 文件名里的随机 token 推导，不写配置文件。
- `send_text` 把 SEND 帧写进管道，立即返回 `SendTicket`。DLL 在微信
  协程线程执行 `DoSend` 后回 ACK；`ticket.wait()` 等这条 ACK。
- 接收：DLL Hook `DoAddMsg`，把 RECV 帧写回管道；宿主管道线程解码后，
  向每个监听的独立有界队列 `try_send`。慢监听最多丢自己的消息，不会
  阻塞管道或其他监听。
- `unload()` 先等已发消息的 ACK（最多 2 秒），再发 STOP 帧；DLL 恢复
  原始字节、移除 VEH、回 STOPPED，然后 `FreeLibraryAndExitThread`。

## 原理

- DLL 注入 `Weixin.exe` 后，Hook `GetCoroCtx`（发送）和 `DoAddMsg`
  （接收），都是 INT3 + VEH。
- 发送走 `GetCoroCtx -> GetMsgSvc -> GetMsgCtx -> DoSend`。
- 只匹配微信 4.2.0.53 的函数字节；版本不符会拒绝 Hook。
- 仅用于学习和授权测试。
