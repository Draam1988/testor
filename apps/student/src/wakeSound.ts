// Звук звонка учителя: резкий одиночный «бип» через Web Audio, без аудиофайлов.
// Браузеры разрешают звук только после жеста пользователя, поэтому при первом
// импорте модуля (он тянется из App.tsx на старте) вешаем одноразовые слушатели
// pointerdown/keydown — они лениво создают и будят единственный AudioContext.

let ctx: AudioContext | null = null;

function getContext(): AudioContext | null {
  if (!ctx) {
    const AC = window.AudioContext ?? (window as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (AC) ctx = new AC();
  }
  return ctx;
}

const unlock = () => {
  const c = getContext();
  if (c && c.state === "suspended") void c.resume().catch(() => {});
};

document.addEventListener("pointerdown", unlock, { once: true });
document.addEventListener("keydown", unlock, { once: true });

/** Резкий короткий «бип»: квадратная волна ~1000 Гц, 0,22 с. Без жеста — тихо выходим. */
export function playWakeSound() {
  try {
    const c = getContext();
    if (!c || c.state !== "running") return;
    const t = c.currentTime;
    const osc = c.createOscillator();
    const gain = c.createGain();
    osc.type = "square";
    osc.frequency.value = 1000;
    gain.gain.setValueAtTime(0, t);
    gain.gain.linearRampToValueAtTime(0.3, t + 0.005); // почти мгновенная атака
    gain.gain.exponentialRampToValueAtTime(0.001, t + 0.22); // короткий затухающий хвост
    osc.connect(gain).connect(c.destination);
    osc.start(t);
    osc.stop(t + 0.22);
  } catch {
    /* звук — необязательное украшение */
  }
}
