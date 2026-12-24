import { useEffect, useState } from "react";
import type { RoomCode } from "@testor/shared";
import { roomCodeCreate, roomCodeDelete, roomCodeRename, roomCodesList } from "../api";
import { LoadError } from "../components/LoadError";
import { useNetwork } from "../network";
import { useDialog } from "../components/Dialog";
import { InlineEdit } from "../components/InlineEdit";
import { Icon } from "../components/Icon";
import { QrPosterPrint } from "../print/QrPosterPrint";

/** Коды кабинетов: постоянные QR-плакаты, которыми начинают уроки (см. README). */
export function RoomCodes() {
  const [loaded, setCodes] = useState<RoomCode[] | null>(null);
  const codes = loaded ?? [];
  const address = useNetwork().address?.url ?? null;
  const [error, setError] = useState<string | null>(null);
  // Отдельно от ошибок действий: перечитывание списка не должно их стирать.
  const [loadError, setLoadError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [newLabel, setNewLabel] = useState("");
  const [newCode, setNewCode] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  const [printing, setPrinting] = useState<RoomCode[] | null>(null);
  const [dialog, ask] = useDialog();

  const run = async <T,>(action: () => Promise<T>): Promise<T | undefined> => {
    try {
      setError(null);
      return await action();
    } catch (e) {
      setError(String(e));
      return undefined;
    }
  };

  const load = () =>
    roomCodesList()
      .then((list) => {
        setCodes(list);
        setLoadError(null);
      })
      .catch((e) => setLoadError(String(e)));

  useEffect(() => {
    load();
  }, []);

  const create = async () => {
    if (!newLabel.trim()) return;
    const rc = await run(() => roomCodeCreate(newLabel, newCode.trim() || null));
    if (rc) {
      setNewLabel("");
      setNewCode("");
      setNotice(`Код ${rc.code} создан — можно печатать плакат.`);
      await load();
    }
  };

  const remove = async (rc: RoomCode) => {
    const ok = await ask({
      title: `Удалить код ${rc.code} («${rc.label}»)?`,
      text: "Печатный плакат перестанет пускать в урок. Идущий урок, который занял этот код, продолжится.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "delete", label: "Удалить", kind: "danger" },
      ],
    });
    if (ok !== "delete") return;
    await run(() => roomCodeDelete(rc.id));
    await load();
  };

  const lastUsed = (rc: RoomCode) =>
    rc.lastUsedAt
      ? `использован ${new Date(rc.lastUsedAt).toLocaleDateString([], { day: "numeric", month: "long" })}`
      : "ещё не использовался";

  return (
    <div className="page roomcodes">
      <div className="page-head">
        <div className="title-block">
          <div className="kicker">Коды кабинетов</div>
          <h1 className="page-title">Напечатайте QR и повесьте в кабинете</h1>
        </div>
        {codes.length > 0 && (
          <div className="page-actions">
            <button className="btn btn-secondary" onClick={() => setPrinting(codes)}>
              <Icon name="qr" /> Печать всех плакатов
            </button>
          </div>
        )}
      </div>

      <LoadError error={loadError} onRetry={load} stale={loaded !== null} />
      {error && (
        <div className="alert" onClick={() => setError(null)}>
          {error}
        </div>
      )}
      {notice && (
        <div className="notice">
          <Icon name="check" size={12} stroke={2.2} /> {notice}
        </div>
      )}

      {address ? (
        <p className="muted small roomcode-addr">
          Плакаты работают, пока программа доступна по адресу <b className="num">{address.replace("http://", "")}</b>.{" "}
          Если адрес сети изменится (другой Wi‑Fi, роутер) — напечатайте плакаты заново.
        </p>
      ) : null}

      <div className="roomcode-new">
        <input
          className="input"
          placeholder="Подпись, напр. Кабинет 302"
          value={newLabel}
          onChange={(e) => setNewLabel(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && create()}
        />
        <input
          className="input roomcode-custom"
          placeholder="Свой код (необязательно)"
          value={newCode}
          onChange={(e) => setNewCode(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && create()}
          title="Латинские буквы и цифры, от 3 до 10 знаков. Оставьте пустым — код придумает программа"
        />
        <button className="btn btn-primary" onClick={create} disabled={!newLabel.trim()}>
          <Icon name="plus" /> Создать код
        </button>
      </div>

      {!loaded ? null : codes.length === 0 ? (
        <p className="empty-note">
          Кодов пока нет. Создайте код для каждого кабинета, где будут проходить уроки, распечатайте плакаты и
          повесьте их. В начале урока вы просто выбираете код кабинета — ученики сканируют плакат, не подходя к
          компьютеру.
        </p>
      ) : (
        <div className="roomcode-grid">
          {codes.map((rc) => (
            <div key={rc.id} className="roomcode-card">
              <div className="roomcode-card-head">
                {editing === rc.id ? (
                  <InlineEdit
                    value={rc.label}
                    onCancel={() => setEditing(null)}
                    onSave={async (label) => {
                      await run(() => roomCodeRename(rc.id, label));
                      setEditing(null);
                      await load();
                    }}
                  />
                ) : (
                  <span className="roomcode-label" onDoubleClick={() => setEditing(rc.id)}>
                    {rc.label}
                  </span>
                )}
                <span className="roomcode-tools">
                  <button className="btn btn-icon" title="Исправить подпись" onClick={() => setEditing(rc.id)}>
                    <Icon name="pen" />
                  </button>
                  <button className="btn btn-icon" title="Удалить код" onClick={() => remove(rc)}>
                    <Icon name="x" />
                  </button>
                </span>
              </div>
              <div className="roomcode-code num">{rc.code}</div>
              <div className="muted small">{lastUsed(rc)}</div>
              <div className="roomcode-card-foot">
                <button className="btn btn-secondary" onClick={() => setPrinting([rc])}>
                  <Icon name="qr" /> Печать плаката
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {printing && <QrPosterPrint codes={printing} onClose={() => setPrinting(null)} />}
      {dialog}
    </div>
  );
}
