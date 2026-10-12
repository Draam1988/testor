import { useEffect, useState } from "react";
import type { ServerInfo } from "@testor/shared";
import { qrSvg, serverInfo } from "../api";

/**
 * QR-код и адрес для телефонов. Сеть компьютера может смениться — адреса
 * перечитываются каждые 3 секунды. По клику QR разворачивается на весь экран.
 */
export function QrPanel({ compact }: { compact?: boolean }) {
  const [info, setInfo] = useState<ServerInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Выбранный адрес хранится по URL, чтобы пережить обновление списка сетей.
  const [selectedUrl, setSelectedUrl] = useState<string | null>(null);
  const [qr, setQr] = useState("");
  const [zoomed, setZoomed] = useState(false);

  useEffect(() => {
    const refresh = () =>
      serverInfo()
        .then(setInfo)
        .catch((e) => setError(String(e)));
    refresh();
    const timer = setInterval(refresh, 3000);
    return () => clearInterval(timer);
  }, []);

  const address = info?.addresses.find((a) => a.url === selectedUrl) ?? info?.addresses[0];

  useEffect(() => {
    if (address) qrSvg(address.url).then(setQr);
    else setQr("");
  }, [address?.url]);

  if (error) return <div className="alert">Сервер для учеников не запустился: {error}</div>;
  if (!info) return null;
  if (!address) {
    return (
      <div className="alert">
        Компьютер не подключён ни к одной сети. Подключитесь к Wi‑Fi роутера или к точке доступа телефона.
      </div>
    );
  }

  return (
    <section className={compact ? "connect compact" : "connect"}>
      <button className="qr" title="Увеличить QR-код" onClick={() => setZoomed(true)} dangerouslySetInnerHTML={{ __html: qr }} />
      <div className="connect-info">
        <p className="muted">Отсканируйте QR-код камерой телефона или откройте адрес:</p>
        <p className="url">{address.url}</p>
        {info.addresses.length > 1 && (
          <label className="iface">
            Сеть:&nbsp;
            <select value={address.url} onChange={(e) => setSelectedUrl(e.target.value)}>
              {info.addresses.map((a) => (
                <option key={a.url} value={a.url}>
                  {a.iface} — {a.ip}
                </option>
              ))}
            </select>
          </label>
        )}
        <button className="ghost" onClick={() => setZoomed(true)}>
          Показать QR на весь экран
        </button>
        <p className="muted hint">Компьютер и телефоны учеников должны быть подключены к одной и той же Wi‑Fi сети.</p>
        <details className="help">
          <summary>Телефон не открывает страницу?</summary>
          <ol>
            <li>Телефон подключён к той же Wi‑Fi сети, что и компьютер (не к мобильному интернету).</li>
            <li>
              Адрес набран точно, с <code>http://</code> в начале. Если телефон предлагает «сеть без интернета» —
              оставайтесь в ней.
            </li>
            <li>
              Windows: при первом запуске разрешите Тестору доступ к сети. Если окно закрыли — «Брандмауэр Защитника
              Windows» → «Разрешить приложению…» → отметьте «Тестор» для частных сетей.
            </li>
            <li>macOS: если спрашивала про входящие подключения — «Разрешить».</li>
            <li>Выключите на компьютере VPN.</li>
            <li>
              Гостевые и школьные сети часто запрещают устройствам видеть друг друга. Надёжнее свой роутер или точка
              доступа с ноутбука или телефона.
            </li>
          </ol>
        </details>
      </div>
      {zoomed && <QrOverlay svg={qr} url={address.url} onClose={() => setZoomed(false)} />}
    </section>
  );
}

/** QR-код на весь экран — для слабых камер и сканирования издалека. */
function QrOverlay({ svg, url, onClose }: { svg: string; url: string; onClose: () => void }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="qr-overlay" onClick={onClose} role="dialog" aria-label="QR-код">
      <div className="qr-big" dangerouslySetInnerHTML={{ __html: svg }} />
      <p className="qr-big-url">{url}</p>
      <p className="qr-big-hint">Нажмите в любом месте или Esc, чтобы закрыть</p>
    </div>
  );
}
