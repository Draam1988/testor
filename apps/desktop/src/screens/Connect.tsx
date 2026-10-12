import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { DeviceConnected } from "@testor/shared";
import { QrPanel } from "../components/QrPanel";

/** Проверка связи: какие телефоны открыли страницу (без урока). */
export function Connect() {
  const [devices, setDevices] = useState<DeviceConnected[]>([]);

  useEffect(() => {
    const unlisten = listen<DeviceConnected>("device-connected", (e) => {
      setDevices((prev) => [e.payload, ...prev.filter((d) => d.ip !== e.payload.ip)]);
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  return (
    <div className="app">
      <QrPanel />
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

function shortUa(ua: string): string {
  if (/iPhone|iPad/.test(ua)) return "iOS";
  if (/Android/.test(ua)) return "Android";
  if (/Windows/.test(ua)) return "Windows";
  if (/Mac OS/.test(ua)) return "macOS";
  return ua.slice(0, 40);
}
