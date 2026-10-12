import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { DeviceConnected, ServerInfo } from "@testor/shared";
import { qrSvg, serverInfo } from "../api";

export function Connect() {
  const [info, setInfo] = useState<ServerInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Выбранный адрес хранится по URL, чтобы пережить обновление списка сетей.
  const [selectedUrl, setSelectedUrl] = useState<string | null>(null);
  const [qr, setQr] = useState("");
  const [qrZoomed, setQrZoomed] = useState(false);
  const [devices, setDevices] = useState<DeviceConnected[]>([]);

  const refresh = () =>
    serverInfo()
      .then(setInfo)
      .catch((e) => setError(String(e)));

  useEffect(() => {
    refresh();
    // Компьютер может переключиться на другую Wi‑Fi сеть — следим и обновляем QR-код.
    const timer = setInterval(refresh, 3000);
    const unlisten = listen<DeviceConnected>("device-connected", (e) => {
      setDevices((prev) => [e.payload, ...prev.filter((d) => d.ip !== e.payload.ip)]);
    });
    return () => {
      clearInterval(timer);
      unlisten.then((f) => f());
    };
  }, []);

  const address =
    info?.addresses.find((a) => a.url === selectedUrl) ?? info?.addresses[0];

  useEffect(() => {
    if (address) qrSvg(address.url).then(setQr);
    else setQr("");
  }, [address?.url]);

  return (
    <div className="app">

      {error && <div className="alert">Сервер не запустился: {error}</div>}

      {info && info.addresses.length === 0 && (
        <div className="alert">
          Компьютер не подключён ни к одной сети. Подключитесь к Wi‑Fi роутера или к точке доступа телефона.
        </div>
      )}

      {info && address && (
        <section className="connect">
          <button
            className="qr"
            title="Увеличить QR-код"
            onClick={() => setQrZoomed(true)}
            dangerouslySetInnerHTML={{ __html: qr }}
          />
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
            <p className="muted hint">
              Компьютер и телефоны учеников должны быть подключены к одной и той же Wi‑Fi сети.
            </p>
          </div>
        </section>
      )}

      {qrZoomed && address && (
        <QrOverlay svg={qr} url={address.url} onClose={() => setQrZoomed(false)} />
      )}

      <section>
        <h2>Подключившиеся устройства: {devices.length}</h2>
        {devices.length === 0 ? (
          <p className="muted">Пока никого. Откройте адрес на телефоне.</p>
        ) : (
          <ul className="devices">
            {devices.map((d) => (
              <li key={d.ip}>
                <b>{d.ip}</b>
                <span className="muted">{shortUa(d.userAgent)}</span>
                <span className="muted">{new Date(d.at).toLocaleTimeString()}</span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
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

function shortUa(ua: string): string {
  if (/iPhone|iPad/.test(ua)) return "iOS";
  if (/Android/.test(ua)) return "Android";
  if (/Windows/.test(ua)) return "Windows";
  if (/Mac OS/.test(ua)) return "macOS";
  return ua.slice(0, 40);
}
