import { useEffect, useState } from "react";
import type { RoomCode } from "@testor/shared";
import { invoke } from "@tauri-apps/api/core";
import { qrSvg } from "../api";
import { selectNetwork, useNetwork } from "../network";

/**
 * Печать QR-плакатов кодов кабинетов: один большой QR на лист (для стены)
 * или компактно несколько на лист. Адрес в QR — текущий, поэтому плакат
 * действителен, пока программа доступна по нему.
 */
export function QrPosterPrint({ codes, onClose }: { codes: RoomCode[]; onClose: () => void }) {
  const [layout, setLayout] = useState<"poster" | "compact">("poster");
  const { info, address } = useNetwork();
  const addresses = info?.addresses ?? [];
  const base = address?.url;
  const [qr, setQr] = useState<Record<string, string>>({});

  useEffect(() => {
    setQr({});
    if (!base) return;
    let live = true;
    Promise.all(
      codes.map(async (rc) => {
        const svg = await qrSvg(`${base}/${rc.code}`);
        return [rc.code, svg] as const;
      }),
    )
      .then((pairs) => live && setQr(Object.fromEntries(pairs)))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [base, codes]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const print = () => {
    if (navigator.userAgent.includes("Mac") && "__TAURI_INTERNALS__" in window)
      invoke("print_window").catch(() => window.print());
    else window.print();
  };

  const pages = layout === "poster" ? codes.map((rc) => [rc]) : chunk(codes, 4);

  return (
    <div className="print-root">
      <div className="print-controls">
        <div className="print-variant">
          <span className="label">Плакаты</span>
          <div className="seg" role="radiogroup" aria-label="Размер плаката">
            <button className={layout === "poster" ? "on" : ""} onClick={() => setLayout("poster")} role="radio" aria-checked={layout === "poster"}>
              Крупно
            </button>
            <button className={layout === "compact" ? "on" : ""} onClick={() => setLayout("compact")} role="radio" aria-checked={layout === "compact"}>
              Компактно
            </button>
          </div>
        </div>
        {addresses.length > 1 && address && (
          <select className="select" value={address.url} onChange={(e) => {
            const chosen = addresses.find((a) => a.url === e.target.value);
            if (chosen) selectNetwork(chosen);
          }}>
            {addresses.map((a) => (
              <option key={a.url} value={a.url}>
                {a.label} · {a.ip}
              </option>
            ))}
          </select>
        )}
        <span className="muted small">Печатать на плотной бумаге, вешать на видном месте</span>
        <button className="btn btn-primary" onClick={print} disabled={codes.some((rc) => !qr[rc.code])}>
          Печать…
        </button>
        <button className="btn btn-ghost ink" onClick={onClose}>
          Закрыть
        </button>
      </div>
      <div className="print-pages">
        {pages.map((page, i) => (
          <div key={i} className={`print-sheet ${i > 0 ? "after" : ""}`}>
            {page.map((rc) => (
              <div key={rc.id} className={`poster ${layout === "compact" ? "poster-small" : ""}`}>
                <div className="poster-label">{rc.label}</div>
                <div className="poster-qr" dangerouslySetInnerHTML={{ __html: qr[rc.code] ?? "" }} />
                <div className="poster-code num">{address ? `${address.url.replace("http://", "")}/${rc.code}` : rc.code}</div>
                <div className="poster-hint">
                  Отсканируйте камерой телефона — и ждите начала урока на экране телефона.
                </div>
              </div>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}

function chunk<T>(list: T[], size: number): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < list.length; i += size) out.push(list.slice(i, i + size));
  return out;
}
