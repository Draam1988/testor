import { useEffect, useMemo, useState } from "preact/hooks";
import type { StudentState } from "@testor/shared";
import { join, leave, ping } from "./api";
import { loadWasInLesson, saveWasInLesson } from "./token";
import { useRoom } from "./useRoom";
import { WorkScreen } from "./WorkScreen";

type Roster = NonNullable<StudentState["roster"]>;

export function App() {
  const { state, online, loadError, refresh, setToken, token, clockOffset } = useRoom();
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
      return loadError ? (
        <Card tone="error" title="Нет связи с компьютером учителя">
          <p class="muted">Проверьте, что телефон подключён к той же Wi‑Fi сети, что и компьютер учителя.</p>
          <button onClick={refresh}>Повторить</button>
        </Card>
      ) : (
        <p class="muted center">Загрузка…</p>
      );
    }

    if (!state.lesson) {
      return wasInLesson ? (
        <Card title="Урок завершён">
          <p class="muted">Спасибо! Страницу можно закрыть.</p>
        </Card>
      ) : (
        <Card title="Урок ещё не начался">
          <p class="muted">Не закрывайте страницу — она обновится сама, когда учитель начнёт урок.</p>
          <div class="spinner" />
        </Card>
      );
    }

    const work = state.work;
    if (state.me && token && work?.active && (work.myStatus === null || work.myStatus === "in_progress")) {
      return (
        <WorkScreen
          key={work.id}
          token={token}
          deadlineAt={work.deadlineAt}
          clockOffset={clockOffset}
          onFinished={refresh}
        />
      );
    }

    if (state.me && work && (work.myStatus === "submitted" || work.myStatus === "closed")) {
      return (
        <Card tone="ok" title={work.myStatus === "closed" ? "Время вышло — работа сдана" : "Работа сдана"}>
          <div class="big">✓</div>
          <p>
            «{work.title}» — {state.me.name}
          </p>
          <p class="muted">
            {work.myStatus === "closed"
              ? "Засчитаны ответы, которые вы успели дать."
              : "Ответы приняты. Изменить их уже нельзя."}
          </p>
          <p class="muted small">Не закрывайте страницу: учитель может запустить следующую работу.</p>
        </Card>
      );
    }

    if (state.me) {
      return (
        <Waiting
          name={state.me.name}
          className={state.lesson.className}
          onNotMe={async () => {
            if (token) await leave(token).catch(() => {});
            setToken(null);
          }}
        />
      );
    }

    const lessonId = state.lesson.id;
    const onJoined = (t: string) => setToken(t);
    return state.lesson.mode === "named" && state.roster ? (
      <PickName lessonId={lessonId} className={state.lesson.className} roster={state.roster} onJoined={onJoined} onError={refresh} />
    ) : (
      <EnterName lessonId={lessonId} onJoined={onJoined} />
    );
  };

  return (
    <main class="screen">
      <header class="top">
        <span class="brand">Тестор</span>
        {state && (
          <span class={online ? "net on" : "net"}>{online ? "на связи" : "нет связи, подключаюсь…"}</span>
        )}
      </header>
      {body()}
    </main>
  );
}

function Card({ title, tone, children }: { title: string; tone?: "error" | "ok"; children?: preact.ComponentChildren }) {
  return (
    <div class={`card ${tone ?? ""}`}>
      <h2>{title}</h2>
      {children}
    </div>
  );
}

/** Именной режим: ученик находит себя в списке класса. */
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
    return (
      <Card title="Это вы?">
        <p class="big-name">{chosen.name}</p>
        {error && <p class="error-text">{error}</p>}
        <div class="buttons">
          <button
            class="primary"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                onJoined((await join({ lessonId, studentId: chosen.studentId })).token);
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
            class="secondary"
            onClick={() => {
              setChosen(null);
              setError(null);
            }}
          >
            Нет, назад
          </button>
        </div>
      </Card>
    );
  }

  return (
    <div class="pick">
      <h2>Найдите себя в списке{className ? ` — ${className}` : ""}</h2>
      {roster.length > 10 && (
        <input
          class="search"
          type="search"
          placeholder="Начните вводить фамилию"
          value={query}
          onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
        />
      )}
      <ul class="names">
        {list.map((r) => (
          <li key={r.studentId}>
            <button class="name" disabled={r.taken} onClick={() => setChosen(r)}>
              {r.name}
              {r.taken && <span class="taken">уже выбрано</span>}
            </button>
          </li>
        ))}
      </ul>
      {list.length === 0 && <p class="muted center">Никого не нашлось</p>}
      <p class="muted small">Если вашего имени нет или оно уже выбрано — скажите учителю.</p>
    </div>
  );
}

/** Открытый режим: ученик вводит фамилию и имя. */
function EnterName({ lessonId, onJoined }: { lessonId: string; onJoined: (token: string) => void }) {
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: Event) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      onJoined((await join({ lessonId, name })).token);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form class="card" onSubmit={submit}>
      <h2>Как вас зовут?</h2>
      <input
        class="name-input"
        autoComplete="name"
        autoCapitalize="words"
        placeholder="Фамилия и имя"
        value={name}
        onInput={(e) => setName((e.target as HTMLInputElement).value)}
      />
      {error && <p class="error-text">{error}</p>}
      <button class="primary" type="submit" disabled={busy || name.trim().length < 2}>
        Войти в урок
      </button>
    </form>
  );
}

function Waiting({ name, className, onNotMe }: { name: string; className: string | null; onNotMe: () => void }) {
  const [confirm, setConfirm] = useState(false);
  return (
    <Card tone="ok" title={name}>
      <div class="big">✓</div>
      <p>Вы в уроке{className ? ` (${className})` : ""}.</p>
      <p class="muted">Ожидайте начала работы — она откроется здесь сама.</p>
      {confirm ? (
        <div class="buttons">
          <p class="muted small">Вернуться к выбору имени?</p>
          <button class="secondary" onClick={onNotMe}>
            Да, выбрать другое имя
          </button>
          <button class="link" onClick={() => setConfirm(false)}>
            Отмена
          </button>
        </div>
      ) : (
        <button class="link" onClick={() => setConfirm(true)}>
          Это не я
        </button>
      )}
    </Card>
  );
}
