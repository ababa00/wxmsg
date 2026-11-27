# 用 Frida 抓微信真实发送对象

这份文档记录 wxmsg 调试期间使用的只读 Frida 抓取方法。目的不是 Hook 发送，
而是**观察微信 UI 自己发消息时，真实 DoSend 对象长什么样**，再据此构造我们自己的
消息对象。

只验证过：Windows x64、微信 `4.2.0.53`、`Weixin.dll` RVA `0x1773830` 为 `DoSend`。

---

## 1. 原理

微信 PC 端发送消息最终会调用 `Weixin.dll!DoSend`。函数开头是：

```text
55 41 57 41 56 41 55 ...
```

x64 参数：

```text
RCX = msgCtx
RDX = status/out
R8  = &VEC
R9  = flag
```

`VEC` 是：

```c
struct VEC {
    SP* begin;
    SP* end;
};

struct SP {
    void* iface;
    void* ctrl;
};
```

`iface = ctrl + 0x10`。Frida 在 `DoSend` 的 `onEnter` 里读 `R8` 指向的
`begin/end`，再读每个 `SP.iface` 的字段即可。

Frida 只读内存，不调用微信函数、不改消息内容。但 Frida 的 `Interceptor.attach`
会临时改写 `DoSend` 开头指令，所以**抓取期间不能注入 wxmsg**（wxmsg 会校验
`DoSend` 原始字节，会报 `unsupported Weixin.dll: DoSend`）。

---

## 2. 准备

- 微信 x64 `4.2.0.53`
- Node.js
- Frida 17.x 的 Node 模块（本机可放在任意目录，用 `NODE_PATH` 指过去）

示例：

```text
C:\work\wx-channel-test\.frida-test\node_modules\frida
```

启动前确认目标 PID（当前窗口标题为“微信”的 `Weixin.exe` 主进程）：

```powershell
Get-Process Weixin | Select-Object Id,MainWindowTitle,WorkingSet64
```

一般取 WorkingSet 最大的 `Weixin.exe`。脚本默认 PID `23408`，可以通过环境变量
`WXMSG_PID` 覆盖。

---

## 3. 运行抓取

脚本在：

```text
tools/frida/capture_node.js
tools/frida/capture_dosend.js
```

运行：

```powershell
$env:NODE_PATH = "C:\work\wx-channel-test\.frida-test\node_modules"
$env:WXMSG_PID = "23408"
node tools\frida\capture_node.js
```

默认抓 180 秒；可以设置：

```powershell
$env:WXMSG_CAPTURE_SECONDS = "300"
$env:WXMSG_CAPTURE_DIR = "C:\work\wx-channel-test\wxmsg\tools\frida\captures"
```

然后**手动在微信 UI 里发消息**。抓取结果：

```text
tools/frida/captures/dosend_capture.jsonl
tools/frida/captures/dosend_<n>_<i>.bin
```

- `.jsonl`：每次 DoSend 的字段摘要
- `.bin`：`iface` 前 `0x1010` 字节的原始内存，便于离线找字符串/指针

---

## 4. Node 侧怎么 attach

Frida 17 的 Node 用法：

```js
const frida = require('frida');

const device = await frida.getLocalDevice();
const session = await device.attach(pid);
const script = await session.createScript(source);
script.message.connect((message) => {
  if (message.type === 'send') {
    // message.payload 就是 Frida 里 send(...) 的对象
  }
});
await script.load();
```

Frida JS 里拿模块基址：

```js
const base = Process.getModuleByName('Weixin.dll').base;
const dosend = base.add(0x1773830);
```

注意 Frida 17 不再使用 `Module.findExportByName`；这里也不是导出函数，直接走
模块基址 + RVA。

---

## 5. DoSend 对象字段

当前已知的布局（微信 4.2.0.53）：

| 字段 | 偏移 | 类型 | 说明 |
|---|---:|---|---|
| vtable | `iface+0x00` | ptr | 消息类 vtable |
| f9c | `iface+0x9C` | u32 | 图片/视频/文件常见为 `1` |
| target | `iface+0xB0` | `std::string` | 目标 wxid |
| f118 | `iface+0x118` | u32 | 消息/媒体类型 |
| f11c | `iface+0x11C` | u32 | 子类型 |
| f128 | `iface+0x128` | u32 | 其他标志 |
| path | `iface+0x120` | `std::wstring` | 图片/视频/文件的本地路径 |
| content | `iface+0x758` | `std::string` | 文本内容；appmsg 不一定在这里 |

MSVC `std::string`：

- size：`+0x10`
- capacity：`+0x18`
- `cap <= 0x0F` 时数据在对象内，否则 `*(void**)base` 是堆指针

MSVC `std::wstring`：

- size：`+0x10`（wchar_t 数量）
- capacity：`+0x18`
- `cap <= 0x07` 时数据在对象内，否则 `*(void**)base` 是堆指针

抓取脚本会同时尝试 UTF-8 和 UTF-16，因为 `+0x120` 是 wstring；用 UTF-8 读会
看到 `can't decode byte 0x00 in position 1`，这是正常的。

---

## 6. 目前抓到的结果

| 类型 | f9c | f118 | f11c | 关键字段 |
|---|---:|---:|---:|---|
| 文本 | - | 1 | 0 | content `+0x758` |
| 图片 | 1 | 3 | 0 | path `+0x120` (wstring) |
| 视频 | 1 | 43 | 0 | path `+0x120` (wstring) |
| 文件 | 1 | 49 | 6 | path `+0x120` (wstring)，appmsg |
| 网页卡片 | 未抓到 DoSend | - | - | 走 appmsg/sendappmsg 路径 |
| 小程序卡片 | 未抓到 DoSend | - | - | 走 appmsg/sendappmsg 路径 |

文件对象即使 `f118=49`，`+0x758` 也不是可读 XML；它的文件信息在对象其他字段。
卡片没有出现在 DoSend，说明不能靠 Hook DoSend 分析卡片，需要转去 Hook
`sendappmsg`/appmsg 发送函数。

---

## 7. 停止与恢复

停止 Node 进程后 Frida 通常会 detach 并恢复 trampoline。确认没有残留：

```powershell
Get-Process -Id 23408 -Module |
  Where-Object { $_.ModuleName -match 'frida|wxmsg' } |
  Select-Object ModuleName,FileName
```

如果 `DoSend` 仍被 Frida 改写，wxmsg 注入会失败：

```text
hook 安装失败: unsupported Weixin.dll: DoSend
```

处理方式：

1. 等待 1–2 秒让 Frida agent 自己恢复
2. 再查模块
3. 还不行就重启微信（Frida agent 在目标进程里时无法安全卸载时）

---

## 8. 下一步：卡片和其他函数

文件/视频目前能通过 DoSend 对象分析；卡片需要找 appmsg 发送函数。可继续尝试：

- Hook `DoAddMsg`（RVA `0x17896ED`）：参考收消息 Hook，入口 `RSI` 是
  `msgCtx`，`msgCtx+0x18` 是消息对象；看卡片插入时是否经过这里。
- 在 `Weixin.dll` 里找 `/cgi-bin/micromsg-bin/sendappmsg` 的引用，定位
  appmsg 请求构造/发送函数，再 Hook 参数里的 XML。
- Hook 64 位 Hook 自己的 `appmsg: to=...` 日志函数（`hook_dump` 里可定位），
  确认千寻的文件/卡片走的是哪条路径。

原则：只读 Hook，不调用微信内部函数，不改内存；参数确认后再改 wxmsg。
