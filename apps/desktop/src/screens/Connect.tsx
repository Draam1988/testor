import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { DeviceConnected } from "@testor/shared";
import { ConnectCheck, TroubleList } from "../components/QrPanel";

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
    <div className="page connect-page">
      <div className="connect-left">
        <div className="title-block">
          <div className="kicker">Без урока</div>
          <h1 className="page-title">Проверка связи</h1>
        </div>
        <ConnectCheck />
      </div>
      <div className="connect-right">
        <div>
          <div className="section-head">
            Подключившиеся устройства <span className="muted">· {devices.length}</span>
          </div>
          {devices.length === 0 ? (
            <p className="empty-note" style={{ borderBottom: "1px solid var(--divider)" }}>
              Пока никого. Откройте адрес на телефоне.
            </p>
          ) : (
            <div className="devices">
              {devices.map((d) => (
                <div key={d.ip}>
                  <span className="sdot online" />
                  <b className="num">{d.ip}</b>
                  <span className="muted">{shortUa(d.userAgent)}</span>
                  <span className="muted num" style={{ marginLeft: "auto" }}>
                    {new Date(d.at).toLocaleTimeString()}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>
        <div>
          <div className="section-head">Телефон не открывает страницу?</div>
          <TroubleList />
        </div>
      </div>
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
