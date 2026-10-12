import { useEffect, useState } from "preact/hooks";
import type { PingResponse } from "@testor/shared";

type Status =
  | { kind: "checking" }
  | { kind: "ok"; ping: PingResponse }
  | { kind: "error"; message: string };

export function App() {
  const [status, setStatus] = useState<Status>({ kind: "checking" });

  const check = async () => {
    setStatus({ kind: "checking" });
    try {
      const res = await fetch("/api/ping", { cache: "no-store" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      setStatus({ kind: "ok", ping: (await res.json()) as PingResponse });
    } catch (e) {
      setStatus({ kind: "error", message: e instanceof Error ? e.message : String(e) });
    }
  };

  useEffect(() => {
    check();
  }, []);

  return (
    <main class="screen">
      <h1>Тестор</h1>
      {status.kind === "checking" && <p class="muted">Проверяю связь…</p>}
      {status.kind === "ok" && (
        <div class="card ok">
          <div class="big">✓</div>
          <p>Связь с компьютером учителя есть.</p>
          <p class="muted">Ожидайте начала работы.</p>
        </div>
      )}
      {status.kind === "error" && (
        <div class="card error">
          <p>Нет связи с компьютером учителя.</p>
          <p class="muted">Проверьте, что телефон подключён к той же Wi‑Fi сети.</p>
          <button onClick={check}>Повторить</button>
        </div>
      )}
    </main>
  );
}
