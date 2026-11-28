const fs = require('fs');
const path = require('path');
const frida = require('frida');

const captureDir = process.env.WXMSG_CAPTURE_DIR || path.join(__dirname, 'captures');
fs.mkdirSync(captureDir, { recursive: true });
const logPath = path.join(captureDir, 'dosend_capture.jsonl');
const targetPid = Number(process.env.WXMSG_PID || 23408);
const captureSeconds = Number(process.env.WXMSG_CAPTURE_SECONDS || 180);
let counter = 0;

function append(line) {
  fs.appendFileSync(logPath, line + '\n');
}

(async () => {
  const device = await frida.getLocalDevice();
  const session = await device.attach(targetPid);
  const source = fs.readFileSync(path.join(__dirname, 'capture_dosend.js'), 'utf8');
  const script = await session.createScript(source);
  script.message.connect((message) => {
    if (message.type !== 'send') {
      if (message.type === 'error') {
        append(JSON.stringify({ event: 'frida-error', error: message.stack || message.description }));
      }
      return;
    }
    const payload = message.payload;
    if (payload.event === 'dosend' && Array.isArray(payload.items)) {
      for (const item of payload.items) {
        if (Array.isArray(item.raw)) {
          const rawFile = `dosend_${counter}_${payload.items.indexOf(item)}.bin`;
          fs.writeFileSync(path.join(captureDir, rawFile), Buffer.from(item.raw));
          item.raw_file = rawFile;
          delete item.raw;
        }
      }
      counter++;
    }
    append(JSON.stringify(payload));
  });
  await script.load();
  append(JSON.stringify({ event: 'attached', pid: targetPid, when: new Date().toISOString() }));
  setTimeout(async () => {
    append(JSON.stringify({ event: 'detach', when: new Date().toISOString() }));
    try { await session.detach(); } catch (_) {}
    process.exit(0);
  }, captureSeconds * 1000);
})().catch((error) => {
  append(JSON.stringify({ event: 'fatal', error: String(error), when: new Date().toISOString() }));
  process.exit(1);
});
