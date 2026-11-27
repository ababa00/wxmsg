# wxmsg

微信 4.2.0.53 的最简消息收发库。核心库不内置 HTTP，消息不走文件，宿主和
注入 DLL 通过命名管道通信；需要跨语言调用时使用 `wxmsg-http`（见下文）。

```rust
wxmsg::inject()?;

// 每个订阅有独立的有界队列；on_msg 不创建线程，由调用方自己消费。
let subscription = wxmsg::on_msg()?;
let listener_id = subscription.id();
std::thread::spawn(move || {
    while let Ok(message) = subscription.recv() {
        println!("{}: {}", message.from, message.content);
    }
});

// send_text 立即返回 ticket；不 wait 就是各发各的。
let first = wxmsg::send_text("filehelper", "hello")?;
let second = wxmsg::send_text("filehelper", "world")?;
first.wait()?;   // 只等这一条；要串行就发一条 wait 一条
second.wait()?;

wxmsg::unload()?;

// 可选
// wxmsg::off_msg(listener_id);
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

## HTTP 服务（wxmsg-http）

`wxmsg-http` 把注入、发送、消息订阅封装成 JSON HTTP API，Python/Node/Go
等语言不需要用 Rust 开发即可调用。HTTP 层使用 axum + tokio，响应统一为：

```json
{"ok":true,"data":null}
{"ok":false,"error":"错误信息"}
```

> **权限要求**：HTTP 服务进程必须和微信同权限运行（通常都以管理员身份启动），
> 否则无法把 `wxmsg_hook.dll` 注入 `Weixin.exe`。

### 启动与配置文件

```text
cargo build --release -p wxmsg-http
target\release\wxmsg-http.exe
target\release\wxmsg-http.exe --config wxmsg-http.json --auto-inject
```

默认读取当前目录的 `wxmsg-http.json`；文件不存在时打印提示并使用默认配置，
不会退出。默认 host 为 `127.0.0.1`，默认端口为 **9999**。配置示例：

```json
{
  "host": "127.0.0.1",
  "port": 9999,
  "token": "",
  "auto_inject": false,
  "callback_url": "http://127.0.0.1:8080/msg"
}
```

- `port`：HTTP 服务端口，默认 9999。
- `callback_url`：收到微信消息后的回调地址，空字符串表示不回调；只支持
  `http://`，`https://` 会打印警告并跳过。
- `token`：为空表示不鉴权；设置后所有请求需带
  `Authorization: Bearer <token>` 或 query `?token=<token>`。
- CLI 的 `--host/--port/--token/--callback-url/--auto-inject` 优先于配置文件；
  `--auto-inject` 启动后尝试注入，失败只打印警告，服务继续运行。

### 回调流程

```text
微信消息
  -> wxmsg-http :9999（消息直接投递到回调队列）
  -> callback worker 后台线程 POST callback_url
  -> 开发者服务 :8080 处理消息
  -> POST http://127.0.0.1:9999/send_text 回复
```

回调 body 是单条消息 JSON：

```json
{"seq":1,"msg_type":1,"timestamp":0,"msg_id":0,"from":"wxid_x","content":"hello"}
```

回调是 fire-and-forget：消息接收和 HTTP API 不会等待回调结果；后台失败
最多重试 2 次（200ms/500ms 间隔），最终失败只打印一行日志。

### 接口一览

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/health` | 服务信息与注入状态 |
| POST | `/inject` | 注入 Hook；重复注入返回 409 |
| POST | `/unload` | 卸载 Hook |
| POST | `/send_text` | 发送文本 |
| POST | `/send_image` | 发送本地图片 |
| POST | `/send_video` | 发送本地视频 |
| POST | `/send_xml` | 发送 appmsg XML |
| POST | `/send_refer_text` | 引用回复文本 |
| GET | `/status` | 注入、监听、回调队列状态 |

> 消息只通过 `callback_url` 以 POST 方式推送，不提供 `/messages` 之类的拉取接口。

### curl 示例

健康检查与状态：

```text
curl http://127.0.0.1:9999/health
curl http://127.0.0.1:9999/status
```

注入与卸载：

```text
curl -X POST http://127.0.0.1:9999/inject
curl -X POST http://127.0.0.1:9999/unload
```

发送文本（`wait` 默认 `true`，等待微信 ACK 后返回 `id` 与 `status0`）：

```text
curl -X POST http://127.0.0.1:9999/send_text -H "Content-Type: application/json" -d "{\"wxid\":\"filehelper\",\"content\":\"hello\",\"wait\":true}"
```

发送图片/视频（`path` 必须是本机存在的绝对路径，路径可用 `/` 或 `\\`）：

```text
curl -X POST http://127.0.0.1:9999/send_image -H "Content-Type: application/json" -d "{\"wxid\":\"filehelper\",\"path\":\"C:/Users/me/Desktop/1.png\",\"wait\":true}"
curl -X POST http://127.0.0.1:9999/send_video -H "Content-Type: application/json" -d "{\"wxid\":\"filehelper\",\"path\":\"C:/Users/me/Desktop/1.mp4\",\"wait\":true}"
```

发送 XML 与引用回复：

```text
curl -X POST http://127.0.0.1:9999/send_xml -H "Content-Type: application/json" -d "{\"wxid\":\"filehelper\",\"xml\":\"<msg><appmsg><title>hello</title></appmsg></msg>\",\"wait\":true}"

curl -X POST http://127.0.0.1:9999/send_refer_text -H "Content-Type: application/json" -d "{\"message\":{\"msg_type\":1,\"timestamp\":0,\"msg_id\":0,\"from\":\"wxid_x\",\"content\":\"hello\"},\"self_wxid\":\"wxid_me\",\"to_wxid\":\"filehelper\",\"text\":\"world\",\"wait\":true}"
```

消息接收方式：在配置中设置 `callback_url`，wxmsg-http 会把每条消息直接 POST
到该地址，不需要轮询。

带 token 的请求：

```text
curl -H "Authorization: Bearer secret" http://127.0.0.1:9999/status
curl "http://127.0.0.1:9999/status?token=secret"
```

### 线程模型

- HTTP 层由 axum + tokio 多线程运行时处理；并发请求上限 64，超出直接返回 503。
- 注入成功后固定 1 个 message pump 线程：从 `wxmsg::Subscription` 循环
  `recv()`，只做回调队列投递，不做任何网络 I/O。
- 配置 `callback_url` 时固定 1 个 callback worker 线程：从容量 4096 的回调
  队列取消息串行 POST，队列满时丢最旧消息并打日志。
- 没有任何按消息创建线程的逻辑；发送请求的 ACK 等待在各自的连接线程内完成。

## 结构

```text
crates/wxmsg-proto  宿主 <-> DLL 的管道帧协议
crates/wxmsg        库：inject / on_msg / off_msg / send_text / send_image / send_video / send_xml / send_refer_text / unload
crates/wxmsg-hook   注入到 Weixin.exe 的 Hook DLL
crates/wxmsg-demo   文本、监听、图片示例
crates/wxmsg-http   JSON HTTP 服务（跨语言调用）
```

## 通信与并发

- 宿主建两个命名管道：`_send`（宿主 -> DLL）和 `_recv`（DLL -> 宿主）。
  名字由注入 DLL 文件名里的随机 token 推导，不写配置文件。
- `send_text` 把 SEND 帧写进管道，立即返回 `SendTicket`。DLL 在微信
  协程线程执行 `DoSend` 后回 ACK；`ticket.wait()` 等这条 ACK。
- 接收：DLL Hook `DoAddMsg`，把 RECV 帧写回管道；宿主管道线程解码后，
  向每个订阅（`Subscription`）的独立有界队列 `try_send`。慢订阅最多丢自己的
  消息，不会阻塞管道或其他订阅；消费线程由调用方决定。
- `unload()` 先等已发消息的 ACK（最多 2 秒），再发 STOP 帧；DLL 恢复
  原始字节、移除 VEH、回 STOPPED，然后 `FreeLibraryAndExitThread`。

## 原理

- DLL 注入 `Weixin.exe` 后，Hook `GetCoroCtx`（发送）和 `DoAddMsg`
  （接收），都是 INT3 + VEH。
- 发送走 `GetCoroCtx -> GetMsgSvc -> GetMsgCtx -> DoSend`。
- 只匹配微信 4.2.0.53 的函数字节；版本不符会拒绝 Hook。
- 仅用于学习和授权测试。
