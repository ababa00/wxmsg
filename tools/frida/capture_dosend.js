// 只读 Frida 脚本：Hook Weixin.dll!DoSend，抓 UI 发文件/视频的真实对象（卡片不经过 DoSend）。
function readStdString(ptr, limit) {
  try {
    const size = ptr.add(0x10).readU64().toNumber();
    const cap = ptr.add(0x18).readU64().toNumber();
    if (size > 0x100000) return '<size:' + size + '>';
    const data = cap > 0x0f ? ptr.readPointer() : ptr;
    if (size === 0) return '';
    return data.readUtf8String(Math.min(size, limit || 4096));
  } catch (e) {
    return '<err:' + e.message + '>';
  }
}

function readStdWString(ptr, limit) {
  try {
    const size = ptr.add(0x10).readU64().toNumber();
    const cap = ptr.add(0x18).readU64().toNumber();
    if (size > 0x100000) return '<size:' + size + '>';
    const data = cap > 0x7 ? ptr.readPointer() : ptr;
    if (size === 0) return '';
    return data.readUtf16String(Math.min(size, limit || 1024));
  } catch (e) {
    return '<err:' + e.message + '>';
  }
}

function dumpOne(sp) {
  const iface = sp.readPointer();
  const ctrl = sp.add(8).readPointer();
  const result = {
    iface: iface.toString(),
    ctrl: ctrl.toString(),
    vtable: iface.readPointer().toString(),
    f9c: iface.add(0x9c).readU32(),
    f118: iface.add(0x118).readU32(),
    f11c: iface.add(0x11c).readU32(),
    f128: iface.add(0x128).readU32(),
    f12c: iface.add(0x12c).readU32(),
    target: readStdString(iface.add(0xb0), 512),
    f120_utf8: readStdString(iface.add(0x120), 512),
    f120_wide: readStdWString(iface.add(0x120), 512),
    content: readStdString(iface.add(0x758), 4096)
  };
  try {
    const raw = iface.readByteArray(0x1010);
    result.raw = Array.from(new Uint8Array(raw));
  } catch (e) {
    result.raw_error = e.message;
  }
  return result;
}

const base = Process.getModuleByName('Weixin.dll').base;
const target = base.add(0x1773830);
send({ event: 'start', base: base.toString(), target: target.toString() });

Interceptor.attach(target, {
  onEnter(args) {
    try {
      const vec = args[2];
      const begin = vec.readPointer();
      const end = vec.add(8).readPointer();
      const count = begin.isNull() ? 0 : end.sub(begin).toInt32() / 16;
      const items = [];
      for (let i = 0; i < Math.min(count, 2); i++) {
        try {
          items.push(dumpOne(begin.add(i * 16)));
        } catch (e) {
          items.push({ error: e.message });
        }
      }
      send({ event: 'dosend', flag: args[3].toInt32(), count, items });
    } catch (e) {
      send({ event: 'error', message: e.message });
    }
  }
});
