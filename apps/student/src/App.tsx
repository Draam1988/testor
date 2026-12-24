import { useEffect, useMemo, useState } from "preact/hooks";
import type { StudentState } from "@testor/shared";
import { join, leave, ping } from "./api";
import { Icon } from "./Icon";
import { hasPendingAnswers, loadWasInLesson, saveWasInLesson } from "./token";
import { lessonCode, useRoom } from "./useRoom";
import { useActivity } from "./useActivity";
import { useLateAnswers } from "./useLateAnswers";
import { Finished } from "./Finished";
import { LateNote } from "./LateNote";
import { WorkScreen } from "./WorkScreen";
import { Readiness } from "./Readiness";
import { WakeUp } from "./WakeUp";

type Roster = NonNullable<StudentState["roster"]>;

/** «Иванов Иван Петрович» → ["Иванов", "Иван Петрович"]. */
export const splitName = (name: string): [string, string] => {
  const i = name.indexOf(" ");
  return i < 0 ? [name, ""] : [name.slice(0, i), name.slice(i + 1)];
};

export function App() {
  const { state, online, loadError, refresh, setToken, token, clockOffset, revision, wake, wakeSeen, connection } = useRoom();
  /** Работа, вопросы которой уже на экране. */
  const [opened, setOpened] = useState<string | null>(null);
  const work = state?.work;
  const tracking = !!work?.active && (work.myStatus === "in_progress" || (work.myStatus === null && opened === `${work.id}:${token}`));
  useActivity(token, work?.id ?? null, tracking, clockOffset, work?.probeUrl ?? null);
  const openWork = state?.me && state.work?.active && (state.work.myStatus === null || state.work.myStatus === "in_progress") ? state.work.id : null;
  const late = useLateAnswers(token, openWork, state !== null, refresh);
  /** Доставленное по другим работам: у текущей число знает сервер. */
  const earlier = Object.entries(late.delivered).reduce((n, [id, k]) => (id === state?.work?.id ? n : n + k), 0);
  // Был ли ученик в уроке — чтобы после завершения показать «урок завершён», а не «ещё не начался».
  const [wasInLesson, setWasInLesson] = useState(loadWasInLesson);

  useEffect(() => {
    ping().catch(() => {}); // для экрана «Проверка связи» у учителя
  }, []);

  useEffect(() => {
    if (state?.me) {
      setWasInLesson(true);
      saveWasInLesson(true);
    } else if (state?.lesson) {
      // Идёт новый урок, а ученик ещё не подписан — прошлый урок больше не важен.
      setWasInLesson(false);
      saveWasInLesson(false);
    }
  }, [state?.me, state?.lesson]);

  const body = () => {
    if (!state) {
      return loadError ? <Offline onRetry={refresh} /> : <div class="state" />;
    }

    if (!state.lesson) {
      return wasInLesson ? (
        <div class="state center">
          <div class="fleuron">❦</div>
          <h1>Урок завершён</h1>
          <div class="rule" />
          <p class="lead">{late.waiting ? "Не закрывайте страницу: отправляем ответы, которые не успели уйти." : "Спасибо. Страницу можно закрыть."}</p>
          <LateNote late={earlier} waiting={0} />
        </div>
      ) : (
        <div class="state">
          <div class="kicker">Ожидание</div>
          <h1>
            Урок ещё
            <br />
            не начался
          </h1>
          <div class="rule" />
          <p class="lead">Не закрывайте страницу. Она обновится сама, когда учитель начнёт урок.</p>
          <div class="dots" aria-hidden="true">
            <span />
            <span />
            <span />
          </div>
        </div>
      );
    }

    if (state.needCode && !state.me) {
      return (
        <div class="state">
          <div class="icon-accent">
            <Icon name="qr" size={40} stroke={1.2} />
          </div>
          <div class="title-block">
            <div class="kicker">{state.lesson.className ? `Урок ${state.lesson.className}` : "Урок идёт"}</div>
            <h1>
              Отсканируйте QR-код
              <br />
              ещё раз
            </h1>
          </div>
          <div class="rule" />
          <p class="lead">
            Наведите камеру на QR-код на экране учителя — или наберите адрес с экрана полностью, вместе с кодом после
            косой черты.
          </p>
        </div>
      );
    }

    const work = state.work;
    if (state.me && token && work?.active && (work.myStatus === null || work.myStatus === "in_progress")) {
      return (
        <WorkScreen
          key={`${work.id}:${token}`}
          token={token}
          name={state.me.name}
          probeUrl={work.probeUrl}
          deadlineAt={work.deadlineAt}
          clockOffset={clockOffset}
          online={online}
          onOpened={(id) => setOpened(`${id}:${token}`)}
          onFinished={refresh}
        />
      );
    }

    if (state.me && token && work && (work.myStatus === "submitted" || work.myStatus === "closed")) {
      return <Finished key={work.id} work={work} name={state.me.name} token={token} revision={revision} waiting={late.waiting} />;
    }

    if (state.me && token) {
      return (
        <Waiting
          token={token}
          online={online}
          connection={connection}
          name={state.me.name}
          className={state.lesson.className}
          onNotMe={async () => {
            await leave(token);
            setToken(null);
          }}
        />
      );
    }

    // Подпись только что снята: списка имён ещё нет.
    if (state.me) return <div class="state" />;

    const lessonId = state.lesson.id;
    const onJoined = (t: string) => setToken(t);
    return state.lesson.mode === "named" && state.roster ? (
      <PickName lessonId={lessonId} className={state.lesson.className} roster={state.roster} onJoined={onJoined} onError={refresh} />
    ) : (
      <EnterName lessonId={lessonId} onJoined={onJoined} />
    );
  };

  const offline = !state ? !!loadError : !online;
  return (
    <main class="screen">
      <header class="top">
        <span class="brand">Тестор</span>
        {(state || loadError) && <span class={offline ? "net off" : "net"}>{offline ? "нет связи" : "на связи"}</span>}
      </header>
      {body()}
      {state?.lesson && !openWork && !(state.me && state.work?.myStatus) && <LateNote title="Прошлая работа. " late={earlier} waiting={late.waiting} />}
      {wake && <WakeUp key={wake.key} onShown={() => wakeSeen(wake)} />}
    </main>
  );
}

/** S13: нет связи с компьютером учителя. */
function Offline({ onRetry }: { onRetry: () => void }) {
  return (
    <div class="offline">
      <div class="icon-bad">
        <Icon name="wifiOff" size={40} stroke={1.2} />
      </div>
      <div class="title-block">
        <div class="kicker bad">Связь потеряна</div>
        <h1>Нет связи с компьютером учителя</h1>
      </div>
      <div class="checklist">
        <div>
          <b>1</b>
          <span>Телефон подключён к той же Wi‑Fi сети, что и компьютер учителя.</span>
        </div>
        <div>
          <b>2</b>
          <span>Мобильный интернет выключен.</span>
        </div>
        <div>
          <b>3</b>
          <span>Учитель не закрыл программу.</span>
        </div>
      </div>
      <button class="btn btn-primary btn-block" onClick={onRetry}>
        <Icon name="retry" size={18} /> Повторить
      </button>
      {/* Обещание правдиво, только если в очереди действительно есть ответы. */}
      {hasPendingAnswers() && <p class="note small center-text">Ваши ответы сохранены на телефоне</p>}
    </div>
  );
}

/** S02–S03: именной урок — ученик находит себя в списке класса. */
function PickName({
  lessonId,
  className,
  roster,
  onJoined,
  onError,
}: {
  lessonId: string;
  className: string | null;
  roster: Roster;
  onJoined: (token: string) => void;
  onError: () => void;
}) {
  const [query, setQuery] = useState("");
  const [chosen, setChosen] = useState<Roster[number] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const list = useMemo(() => {
    const q = query.trim().toLowerCase().replace(/ё/g, "е");
    return q ? roster.filter((r) => r.name.toLowerCase().replace(/ё/g, "е").includes(q)) : roster;
  }, [query, roster]);

  if (chosen) {
    const [surname, given] = splitName(chosen.name);
    return (
      <div class="confirm">
        <div class="kicker">Это вы?</div>
        <div class="who">
          <div class="surname">{surname}</div>
          {given && <div class="given">{given}</div>}
        </div>
        {className && <div class="cls">Класс {className}</div>}
        {error && <p class="error-text">{error}</p>}
        <div class="buttons">
          <button
            class="btn btn-primary btn-block"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                onJoined((await join({ lessonId, studentId: chosen.studentId, code: lessonCode })).token);
              } catch (e) {
                setError(e instanceof Error ? e.message : String(e));
                onError();
              } finally {
                setBusy(false);
              }
            }}
          >
            Да, это я
          </button>
          <button
            class="btn btn-ghost"
            onClick={() => {
              setChosen(null);
              setError(null);
            }}
          >
            Нет, вернуться к списку
          </button>
        </div>
      </div>
    );
  }

  return (
    <div class="page">
      <div class="title-block">
        <div class="kicker">{className ? `Класс ${className} · именной урок` : "Именной урок"}</div>
        <h1>
          Найдите себя
          <br />в списке
        </h1>
      </div>
      <label class="underline-field">
        <Icon name="search" size={18} />
        <input
          type="search"
          placeholder="Начните вводить фамилию"
          value={query}
          onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
        />
      </label>
      <div class="names">
        {list.map((r) => {
          const [surname, given] = splitName(r.name);
          return (
            <button key={r.studentId} class="name-row" disabled={r.taken} onClick={() => setChosen(r)}>
              <span>
                <span class="surname">{surname}</span> {given}
              </span>
              {r.taken ? (
                <span class="taken">уже выбрано</span>
              ) : (
                <span class="chev">
                  <Icon name="chev" size={18} />
                </span>
              )}
            </button>
          );
        })}
        {list.length === 0 && <p class="note">Никого не нашлось — проверьте фамилию.</p>}
      </div>
      <p class="note">Если вашего имени нет или его уже кто-то выбрал, скажите учителю.</p>
    </div>
  );
}

/** S04: открытый урок — ученик вводит фамилию и имя. */
function EnterName({ lessonId, onJoined }: { lessonId: string; onJoined: (token: string) => void }) {
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: Event) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      onJoined((await join({ lessonId, name, code: lessonCode })).token);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form class="enter" onSubmit={submit}>
      <div class="title-block">
        <div class="kicker">Открытый урок</div>
        <h1>Как вас зовут?</h1>
      </div>
      <div class="field">
        <label class="field-label" for="student-name">
          Фамилия и имя
        </label>
        <input
          id="student-name"
          class="name-input"
          autoComplete="name"
          autoCapitalize="words"
          value={name}
          onInput={(e) => setName((e.target as HTMLInputElement).value)}
        />
        <div class="note small">Так учитель увидит вас в журнале</div>
      </div>
      {error && <p class="error-text">{error}</p>}
      <button class="btn btn-primary btn-block" type="submit" disabled={busy || name.trim().length < 2}>
        Войти в урок <Icon name="arrow" size={18} />
      </button>
    </form>
  );
}

/** S05: комната ожидания. */
function Waiting({ token, online, connection, name, className, onNotMe }: { token: string; online: boolean; connection: number; name: string; className: string | null; onNotMe: () => Promise<void> }) {
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <div class="state center waiting">
      <div class="circle-check">
        <Icon name="check" size={28} stroke={1.3} />
      </div>
      <div class="title-block">
        <div class="kicker">Вы в уроке{className ? ` · ${className}` : ""}</div>
        <h1>{name}</h1>
      </div>
      <Readiness token={token} online={online} connection={connection} />
      <div class="rule" />
      <p class="lead">
        Ждём начала работы.
        <br />
        Она откроется на этом экране сама.
      </p>
      {confirm ? (
        <div class="buttons">
          <p class="note">Вернуться к выбору имени?</p>
          {error && <p class="error-text">{error}</p>}
          <button
            class="btn btn-secondary btn-block"
            onClick={() => (setError(null), onNotMe()).catch((e) => setError(e instanceof Error ? e.message : String(e)))}
          >
            Да, выбрать другое имя
          </button>
          <button class="link muted" onClick={() => { setError(null); setConfirm(false); }}>
            Отмена
          </button>
        </div>
      ) : (
        <button class="link muted" style={{ marginTop: 24 }} onClick={() => setConfirm(true)}>
          Это не я
        </button>
      )}
    </div>
  );
}
