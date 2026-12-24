import { useEffect, useState } from "preact/hooks";
import { ready } from "./api";
import { Icon } from "./Icon";
import { safeStorage } from "./token";

const KEY = "testor.ready";

/** Подготовка телефона до начала работы. Программа телефон не проверяет — ученик подтверждает сам. */
export function Readiness({ token, online, connection }: { token: string; online: boolean; connection: number }) {
  const [done, setDone] = useState(() => safeStorage()?.getItem(KEY) === token);

  // Повтор при каждом подключении: программу могли перезапустить, а готовность живёт в её памяти.
  useEffect(() => {
    if (!done || !online) return;
    let timer = 0;
    let stopped = false;
    const send = () =>
      ready(token).catch(() => {
        if (!stopped) timer = window.setTimeout(send, 3000);
      });
    void send();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [done, online, connection, token]);

  const confirm = () => {
    try {
      safeStorage()?.setItem(KEY, token);
    } catch {
      /* приватный режим: после перезагрузки попросим ещё раз */
    }
    setDone(true);
  };

  if (done) {
    return (
      <p class="ready-done">
        <Icon name="check" size={18} /> Телефон готов. Не закрывайте страницу.
      </p>
    );
  }
  return (
    <div class="readiness">
      <div class="kicker">Подготовьте телефон</div>
      <div class="checklist">
        <div>
          <b>1</b>
          <span>Включите авиарежим, а потом снова Wi‑Fi — сеть учителя.</span>
        </div>
        <div>
          <b>2</b>
          <span>Экран не должен гаснуть сам: поставьте в настройках экрана автоблокировку на 5 минут или дольше. Погасший экран учитель увидит как уход со страницы.</span>
        </div>
        <div>
          <b>3</b>
          <span>Включите «Не беспокоить», чтобы уведомления не мешали.</span>
        </div>
      </div>
      <button class="btn btn-primary btn-block" onClick={confirm}>
        Всё готово
      </button>
    </div>
  );
}
