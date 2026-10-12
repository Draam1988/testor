import { useEffect, useState } from "react";
import type { NetAddress, ServerInfo } from "@testor/shared";
import { qrSvg, serverInfo } from "../api";
import { Icon } from "./Icon";

/**
 * Адрес сервера для телефонов. Сеть компьютера может смениться — адреса перечитываются
 * каждые 3 секунды. Выбранный адрес хранится по URL, чтобы пережить обновление списка.
 */
export function useConnection(joinCode = "") {
  const [info, setInfo] = useState<ServerInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selectedUrl, setSelectedUrl] = useState<string | null>(null);
  const [qr, setQr] = useState("");

  useEffect(() => {
    const refresh = () =>
      serverInfo()
        .then(setInfo)
        .catch((e) => setError(String(e)));
    refresh();
    const timer = setInterval(refresh, 3000);
    return () => clearInterval(timer);
  }, []);

  const address = info?.addresses.find((a) => a.url === selectedUrl) ?? info?.addresses[0] ?? null;
  // Адрес урока: http://ip:port/КОД — код пускает в урок (см. «Новый QR»).
  const url = address ? (joinCode ? `${address.url}/${joinCode}` : address.url) : "";

  useEffect(() => {
    if (url) qrSvg(url).then(setQr);
    else setQr("");
  }, [url]);

  return { info, error, address, url, qr, select: setSelectedUrl };
}

/** «192.168.1.73:8765/K7QX2» — порт приглушён, код урока выделен. */
export function Address({ address, code, large }: { address: NetAddress; code?: string; large?: boolean }) {
  const port = address.url.slice(address.url.lastIndexOf(":"));
  return (
    <span className={large ? "address large num" : "address num"}>
      {address.ip}
      <span className="port">{port}</span>
      {code && <span className="code">/{code}</span>}
    </span>
  );
}

/** Проблемы с сетью: компьютер не в сети или сервер не запустился. */
function NetProblem({ error }: { error: string | null }) {
  return (
    <div className="alert warn">
      <Icon name="alert" size={14} />
      {error
        ? `Сервер для учеников не запустился: ${error}`
        : "Компьютер не подключён ни к одной сети. Подключитесь к Wi‑Fi роутера или к точке доступа."}
    </div>
  );
}

/** Выбор сети, если у компьютера их несколько. */
function NetSelect({ info, address, select }: { info: ServerInfo; address: NetAddress; select: (url: string) => void }) {
  if (info.addresses.length < 2) return null;
  return (
    <select className="select" value={address.url} onChange={(e) => select(e.target.value)} title="Сеть">
      {info.addresses.map((a) => (
        <option key={a.url} value={a.url}>
          {a.label} · {a.ip}
        </option>
      ))}
    </select>
  );
}

/** T09: блок «Подключение» — QR, адрес, на весь экран, новый QR, подсказки. */
export function ConnectBlock({ kicker, joinCode, onNewCode }: { kicker: string; joinCode: string; onNewCode: () => void }) {
  const { info, error, address, url, qr, select } = useConnection(joinCode);
  const [zoomed, setZoomed] = useState(false);
  const [help, setHelp] = useState(false);

  return (
    <div className="connect-block">
      <div className="kicker">Подключение</div>
      {!info ? null : !address ? (
        <NetProblem error={error} />
      ) : (
        <>
          <div className="connect-main">
            <button className="qr-frame" title="Показать QR на весь экран" onClick={() => setZoomed(true)} dangerouslySetInnerHTML={{ __html: qr }} />
            <div className="connect-info">
              <span className="muted">Камерой телефона или по адресу</span>
              <Address address={address} code={joinCode} />
              <NetSelect info={info} address={address} select={select} />
              <div className="connect-buttons">
                <button className="btn btn-secondary" onClick={() => setZoomed(true)}>
                  <Icon name="max" /> QR на весь экран
                </button>
                <button className="btn btn-ghost ink" onClick={onNewCode} title="Новый код урока: старый QR перестанет пускать">
                  <Icon name="retry" /> Новый QR
                </button>
              </div>
            </div>
          </div>
          <p className="muted small">Компьютер и телефоны должны быть в одной Wi‑Fi сети.</p>
          <button className="link" onClick={() => setHelp(!help)}>
            <Icon name={help ? "down" : "chev"} size={14} /> Телефон не открывает страницу?
          </button>
          {help && <TroubleList />}
          {zoomed && <QrOverlay svg={qr} url={url} kicker={kicker} onClose={() => setZoomed(false)} />}
        </>
      )}
    </div>
  );
}

/** T12: свёрнутая строка подключения во время работы — для опоздавших. */
export function ConnectLine({ kicker, joinCode, onNewCode }: { kicker: string; joinCode: string; onNewCode: () => void }) {
  const { address, url, qr } = useConnection(joinCode);
  const [zoomed, setZoomed] = useState(false);
  if (!address) return null;
  return (
    <div className="connect-line">
      <Icon name="qr" /> Подключение: <b className="num">{url.replace("http://", "")}</b> ·
      <button className="link" onClick={() => setZoomed(true)}>
        QR на весь экран
      </button>
      ·
      <button className="link" onClick={onNewCode}>
        новый QR
      </button>
      {zoomed && <QrOverlay svg={qr} url={url} kicker={kicker} onClose={() => setZoomed(false)} />}
    </div>
  );
}

/** T18: QR и адрес для «Проверки связи». */
export function ConnectCheck() {
  const { info, error, address, url, qr, select } = useConnection();
  const [zoomed, setZoomed] = useState(false);
  if (!info) return null;
  if (!address) return <NetProblem error={error} />;
  return (
    <>
      <button className="qr-frame large" title="Показать QR на весь экран" onClick={() => setZoomed(true)} dangerouslySetInnerHTML={{ __html: qr }} />
      <Address address={address} large />
      <NetSelect info={info} address={address} select={select} />
      <button className="btn btn-secondary" style={{ alignSelf: "flex-start" }} onClick={() => setZoomed(true)}>
        <Icon name="max" /> QR на весь экран
      </button>
      {zoomed && <QrOverlay svg={qr} url={url} kicker="Проверка связи" onClose={() => setZoomed(false)} />}
    </>
  );
}

/** T15: QR на весь экран — всегда светлый (для сканирования), читается с проектора. */
export function QrOverlay({ svg, url, kicker, onClose }: { svg: string; url: string; kicker: string; onClose: () => void }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="qr-overlay" onClick={onClose} role="dialog" aria-label="QR-код">
      <div className="qr-overlay-kicker">{kicker}</div>
      <div className="qr-overlay-code" dangerouslySetInnerHTML={{ __html: svg }} />
      <div className="qr-overlay-url num">{url.replace("http://", "")}</div>
      <div className="qr-overlay-hint">Нажмите в любом месте или Esc, чтобы закрыть</div>
    </div>
  );
}

const TROUBLE: [string, string][] = [
  ["Одна сеть.", "Телефон подключён к той же Wi‑Fi сети, что и компьютер, а не к мобильному интернету."],
  ["Точный адрес.", "Набран полностью, с http:// в начале. Если телефон пишет «сеть без интернета» — оставайтесь в ней."],
  ["Windows.", "Разрешите Тестору доступ к сети: «Брандмауэр Защитника Windows» → «Разрешить приложению…» → отметьте «Тестор» для частных сетей."],
  ["macOS.", "На вопрос о входящих подключениях ответьте «Разрешить»."],
  ["VPN.", "Выключите его на компьютере."],
  ["Школьная сеть.", "Гостевые и школьные сети часто изолируют устройства. Надёжнее свой роутер или точка доступа."],
];

/** Нумерованный список причин, почему телефон не открывает страницу. */
export function TroubleList() {
  return (
    <div className="trouble">
      {TROUBLE.map(([head, text], i) => (
        <div key={head}>
          <span className="trouble-n">{i + 1}</span>
          <span>
            <b>{head}</b> {text}
          </span>
        </div>
      ))}
    </div>
  );
}
