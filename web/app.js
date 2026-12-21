// Оболочка вокруг Bevy-wasm: загрузка, оверлей, защита от жестов браузера.
const overlay = document.getElementById("overlay");
const statusEl = document.getElementById("status");
const hint = document.getElementById("hint");
const errorEl = document.getElementById("error");

function showError(message) {
  errorEl.hidden = false;
  errorEl.textContent = message;
  overlay.classList.add("hidden");
}

// Эти функции вызывает Rust.
window.__boyarstvoReady = () => {
  overlay.classList.add("hidden");
  hint.classList.add("show");
  window.setTimeout(() => hint.classList.remove("show"), 7000);
};
window.__boyarstvoFailed = (message) => showError(String(message));

// Гасим жесты браузера, которые мешают управлению взглядом.
for (const type of ["contextmenu", "gesturestart", "gesturechange", "gestureend", "dblclick"]) {
  document.addEventListener(type, (event) => event.preventDefault(), { passive: false });
}
// preventDefault только у cancelable-событий: иначе Chrome ругается в консоль,
// когда жест уже обрабатывается как прокрутка/зум.
document.addEventListener(
  "touchmove",
  (event) => {
    if (event.cancelable) event.preventDefault();
  },
  { passive: false },
);
document.addEventListener(
  "touchstart",
  (event) => {
    // Не даём iOS Safari «оттянуть» страницу или зумить двумя пальцами.
    if (event.touches.length > 1 && event.cancelable) event.preventDefault();
  },
  { passive: false },
);

async function boot() {
  // Проверяем WebGL2 до загрузки тяжёлого wasm.
  const probe = document.createElement("canvas");
  if (!probe.getContext("webgl2")) {
    showError("Ваш браузер не умеет WebGL2. Обновите браузер или откройте игру в Chrome / Safari.");
    return;
  }
  try {
    statusEl.textContent = "Загрузка движка…";
    // wasm-bindgen --target web: default-экспорт — асинхронная инициализация.
    const { default: init } = await import("./boyarstvo.js");
    statusEl.textContent = "Загрузка сцены…";
    await init();
  } catch (error) {
    console.error(error);
    showError("Не удалось загрузить игру: " + (error && error.message ? error.message : error));
  }
}

boot();
