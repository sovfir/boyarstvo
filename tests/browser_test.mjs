// CDP-тест v3: «настоящий» DPR=2 путь (--force-device-scale-factor=2), без
// CDP-эмуляции размеров окна. Проверки: чувствительность тача и мыши, кламп
// наклона, полный оборот, шов панорамы в центре, разрешение канваса.
import { spawn } from "node:child_process";
import { writeFileSync, mkdirSync, rmSync, openSync, closeSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const step = (m) => console.error("[step]", m, new Date().toISOString().slice(11, 19));
const watchdog = setTimeout(() => { step("WATCHDOG timeout"); process.exit(3); }, 150000);
const PORT = 9337;
const PAGE_URL = process.env.URL || "http://127.0.0.1:8099/";
// Требует: локальный сервер из dist/ на 8099 (python3 -m http.server 8099) и Chrome.
const OUT = fileURLToPath(new URL("./shots/", import.meta.url));
mkdirSync(OUT, { recursive: true });
const profile = "/tmp/boyarstvo-cdp-profile3";
rmSync(profile, { recursive: true, force: true });

const logFd = openSync("/tmp/boyarstvo-chrome3.log", "w");
const chrome = spawn(
  CHROME,
  [
    "--headless=new",
    `--remote-debugging-port=${PORT}`,
    `--user-data-dir=${profile}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--hide-scrollbars",
    "--mute-audio",
    "--remote-allow-origins=*",
    "--no-sandbox",
    "--disable-gpu-sandbox",
    "--force-device-scale-factor=2",
    "--window-size=500,701",
    "about:blank",
  ],
  { stdio: ["ignore", "ignore", logFd] },
);
closeSync(logFd);
process.on("exit", () => {
  try {
    chrome.kill("SIGKILL");
  } catch {}
});

async function waitJson(path, tries = 100) {
  for (let i = 0; i < tries; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${PORT}${path}`);
      if (r.ok) return await r.json();
    } catch {}
    await sleep(100);
  }
  throw new Error("chrome not ready");
}
step("chrome spawned");
const targets = await waitJson("/json/list");
step("targets " + targets.length);
await sleep(800);
const ws = new WebSocket(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
await new Promise((res, rej) => {
  ws.onopen = res;
  ws.onerror = rej;
});
step("ws open");
let nextId = 0;
const pending = new Map();
const consoleMsgs = [];
ws.onmessage = (ev) => {
  const msg = JSON.parse(ev.data);
  if (msg.id && pending.has(msg.id)) {
    const { resolve, reject } = pending.get(msg.id);
    pending.delete(msg.id);
    msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result);
  } else if (msg.method === "Runtime.consoleAPICalled") {
    consoleMsgs.push({
      type: msg.params.type,
      text: msg.params.args
        .map((a) => a.value ?? a.description ?? "")
        .join(" ")
        .slice(0, 300),
    });
  } else if (msg.method === "Runtime.exceptionThrown") {
    consoleMsgs.push({ type: "exception", text: JSON.stringify(msg.params.exceptionDetails).slice(0, 400) });
  } else if (msg.method === "Log.entryAdded") {
    consoleMsgs.push({ type: "log:" + msg.params.entry.level, text: msg.params.entry.text.slice(0, 300) });
  }
};
const send = (method, params = {}) =>
  new Promise((resolve, reject) => {
    const id = ++nextId;
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, method, params }));
  });
const evaluate = async (expression) => {
  const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails));
  return r.result.value;
};
const shot = async (name) => {
  const res = await Promise.race([
    send("Page.captureScreenshot", { format: "png" }),
    new Promise((_, rej) => setTimeout(() => rej(new Error("screenshot timeout")), 20000)),
  ]);
  writeFileSync(OUT + name, Buffer.from(res.data, "base64"));
  step("shot " + name);
  return name;
};
const deg = (r) => (r * 180) / Math.PI;
const rad = (d) => (d * Math.PI) / 180;

await send("Page.enable");
await send("Runtime.enable");
await send("Log.enable");
await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });

async function waitReady() {
  for (let i = 0; i < 400; i++) {
    await sleep(100);
    try {
      if (await evaluate(`!!document.getElementById('overlay')?.classList.contains('hidden')`)) return true;
    } catch {}
  }
  return false;
}
async function state() {
  return await evaluate(`(async () => {
    const m = await import('./boyarstvo.js');
    const s = m.boyarstvo_state();
    return { yaw: s[0], pitch: s[1], width: s[2], height: s[3], scale: s[4], vfov: s[5] };
  })()`);
}
function hfovOf(st) {
  const aspect = st.width / st.height;
  return 2 * Math.atan(Math.tan(st.vfov / 2) * aspect);
}
async function touchDrag(x0, y0, x1, y1, steps) {
  const pt = (x, y) => ({ x, y, id: 1, radiusX: 6, radiusY: 6, force: 1 });
  await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [pt(x0, y0)] });
  for (let i = 1; i <= steps; i++) {
    const t = i / steps;
    await send("Input.dispatchTouchEvent", {
      type: "touchMove",
      touchPoints: [pt(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)],
    });
    await sleep(16);
  }
  await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}
async function mouseDrag(x0, y0, x1, y1, steps) {
  await send("Input.dispatchMouseEvent", { type: "mousePressed", x: x0, y: y0, button: "left", buttons: 1, clickCount: 1 });
  for (let i = 1; i <= steps; i++) {
    const t = i / steps;
    await send("Input.dispatchMouseEvent", {
      type: "mouseMoved",
      x: x0 + (x1 - x0) * t,
      y: y0 + (y1 - y0) * t,
      button: "left",
      buttons: 1,
    });
    await sleep(16);
  }
  await send("Input.dispatchMouseEvent", { type: "mouseReleased", x: x1, y: y1, button: "left", buttons: 0, clickCount: 1 });
}

step("navigate");
await send("Page.navigate", { url: PAGE_URL });
step("navigated; waiting ready");
console.log("ready:", await waitReady());
step("ready done");
await sleep(1500);

let st = await state();
let hfov = hfovOf(st);
console.log(
  "state0:",
  JSON.stringify({ yawDeg: +deg(st.yaw).toFixed(2), pitchDeg: +deg(st.pitch).toFixed(2), width: st.width, height: st.height, scale: st.scale, vfovDeg: +deg(st.vfov).toFixed(2), hfovDeg: +deg(hfov).toFixed(2) }),
);
console.log("js env:", JSON.stringify(await evaluate(`(() => { const c = document.getElementById('bevy'); const r = c.getBoundingClientRect(); return { dpr: devicePixelRatio, cssW: r.width, cssH: r.height, bufW: c.width, bufH: c.height }; })()`)));
await shot("0_start.png");

// A. Свайп пальцем вправо на 100 CSS px.
let yaw0 = st.yaw;
await touchDrag(250, 350, 350, 350, 40);
await sleep(1800);
st = await state();
let expected = yaw0 + (100 * hfov) / st.width;
console.log("A touch drag 100px: yaw", deg(st.yaw).toFixed(2), "expected", deg(expected).toFixed(2), "err", deg(st.yaw - expected).toFixed(3));
await shot("1_touch_right_100.png");

// B. Наклон вниз до упора (тач).
await touchDrag(250, 60, 250, 520, 80);
await sleep(1800);
st = await state();
const limit = Math.min(0.45 * Math.PI - st.vfov / 2, rad(50));
console.log("B pitch down limit:", deg(st.pitch).toFixed(2), "expected", deg(limit).toFixed(2));
await shot("2_pitch_down.png");

// C. Ещё вниз — без изменений.
await touchDrag(250, 60, 250, 520, 80);
await sleep(1800);
const stC = await state();
console.log("C pitch extra down delta:", deg(stC.pitch - st.pitch).toFixed(4));

// D. Наклон вверх до упора.
for (let i = 0; i < 4; i++) await touchDrag(250, 480, 250, 60, 70);
await sleep(1800);
st = await state();
console.log("D pitch up limit:", deg(st.pitch).toFixed(2), "expected", deg(limit).toFixed(2));
await shot("3_pitch_up.png");

// E. Полный оборот с чистого листа (релоад): yaw += 2π.
await send("Page.reload", { ignoreCache: true });
console.log("reload ready:", await waitReady());
await sleep(1500);
st = await state();
hfov = hfovOf(st);
yaw0 = st.yaw;
await shot("4_reload_start.png");
await touchDrag(20, 350, 20 + (st.width * 2 * Math.PI) / hfov, 350, 140);
await sleep(2200);
st = await state();
console.log("E full turn: yaw", deg(st.yaw).toFixed(2), "expected", deg(yaw0 + 2 * Math.PI).toFixed(2), "err", deg(st.yaw - yaw0 - 2 * Math.PI).toFixed(3));
await shot("5_full_turn.png");

// F. Пол-оборота: шов панорамы в центре экрана.
await send("Page.reload", { ignoreCache: true });
console.log("reload2 ready:", await waitReady());
await sleep(1500);
st = await state();
hfov = hfovOf(st);
await touchDrag(20, 350, 20 + (st.width * Math.PI) / hfov, 350, 120);
await sleep(2200);
st = await state();
console.log("F half turn: yaw", deg(st.yaw).toFixed(2), "expected 180, err", deg(st.yaw - Math.PI).toFixed(3));
await shot("6_seam_center.png");

// G. Мышь (десктоп): тянем влево на 100 CSS px → yaw уменьшается на hfov*100/width.
await send("Page.reload", { ignoreCache: true });
console.log("reload3 ready:", await waitReady());
await sleep(1500);
st = await state();
hfov = hfovOf(st);
yaw0 = st.yaw;
await mouseDrag(300, 350, 200, 350, 30);
await sleep(1800);
st = await state();
expected = yaw0 - (100 * hfov) / st.width;
console.log("G mouse drag -100px: yaw", deg(st.yaw).toFixed(2), "expected", deg(expected).toFixed(2), "err", deg(st.yaw - expected).toFixed(3));
await shot("7_mouse_left_100.png");

const errors = consoleMsgs.filter((m) => /error|exception|panic/i.test(m.type) || /error|panic/i.test(m.text));
console.log("console errors:", JSON.stringify(errors, null, 1));
clearTimeout(watchdog);
ws.close();
process.exit(0);
