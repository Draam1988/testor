// Общие типы для интерфейса учителя, сайта ученика и (зеркально) Rust-части.

/** Ответ сервера на GET /api/ping — проверка связи телефона с программой. */
export interface PingResponse {
  app: "testor";
  version: string;
  serverTime: number;
}

/** Сетевой адрес, на котором доступен сервер для учеников. */
export interface NetAddress {
  iface: string;
  ip: string;
  url: string;
}

/** Состояние сервера для учеников (команда Tauri `server_info`). */
export interface ServerInfo {
  port: number;
  addresses: NetAddress[];
}

/** Событие Tauri `device-connected`: телефон открыл страницу. */
export interface DeviceConnected {
  ip: string;
  userAgent: string;
  at: number;
}

// ── Тест (содержимое файла .test) ─────────────────────────────────────────

/** Тип вопроса. Этап 1: один или несколько правильных вариантов. */
export type QuestionType = "single" | "multiple";

export interface AnswerOption {
  id: string;
  text: string;
  imageId: string | null;
  correct: boolean;
}

export interface Question {
  id: string;
  type: QuestionType;
  text: string;
  imageId: string | null;
  points: number;
  /** Настройки, специфичные для типа вопроса (задел на будущие типы). */
  data: Record<string, unknown>;
  options: AnswerOption[];
}

/** Картинка внутри теста. data — содержимое в base64. */
export interface Asset {
  mime: string;
  data: string;
}

export interface TestDoc {
  title: string;
  subject: string;
  author: string;
  createdAt: number;
  updatedAt: number;
  /** Параметры запуска работы по умолчанию. */
  settings: Record<string, unknown>;
  questions: Question[];
  assets: Record<string, Asset>;
}

/** Элемент списка недавних тестов. */
export interface RecentTest {
  path: string;
  title: string;
  openedAt: number;
  exists: boolean;
}

// ── Журнал: классы и ученики ──────────────────────────────────────────────

export interface SchoolClass {
  id: string;
  name: string;
  studentCount: number;
}

export interface Student {
  id: string;
  classId: string;
  name: string;
}

export interface AddStudentsResult {
  added: Student[];
  /** Уже были в классе — не добавлены повторно. */
  skipped: string[];
}

// ── Урок и комната ожидания ───────────────────────────────────────────────

/** open — ученик сам вводит имя; named — выбирает себя из списка класса. */
export type LessonMode = "open" | "named";

export interface Lesson {
  id: string;
  mode: LessonMode;
  classId: string | null;
  className: string | null;
  startedAt: number;
}

/** absent — не подключался; online — на связи; offline — подписан, но связь пропала. */
export type Presence = "absent" | "online" | "offline";

export interface RosterEntry {
  studentId: string | null;
  participantId: string | null;
  name: string;
  presence: Presence;
  /** Прогресс по текущей (или последней) работе урока. */
  progress: AttemptProgress | null;
}

/** Состояние урока для окна учителя (команда `lesson_view`). */
export interface LessonView {
  lesson: Lesson;
  /** Идущая работа или последняя завершённая в уроке. */
  work: Work | null;
  entries: RosterEntry[];
}

/** Состояние для телефона ученика (GET /api/state). */
export interface StudentState {
  lesson: { id: string; mode: LessonMode; className: string | null } | null;
  me: { participantId: string; name: string } | null;
  /** Список класса для выбора себя (именной режим, пока ученик не подписан). */
  roster: { studentId: string; name: string; taken: boolean }[] | null;
  /** Идущая работа или последняя, в которой ученик участвовал. */
  work: StudentWork | null;
  /** Время программы учителя — по нему сверяется таймер. */
  serverNow: number;
}

export interface JoinRequest {
  lessonId: string;
  studentId?: string;
  name?: string;
}

export interface JoinResponse {
  token: string;
  participantId: string;
}

/** События по WebSocket с ноутбука на телефон. */
export type RoomEvent =
  | { type: "refresh" }
  | { type: "lesson_started" }
  | { type: "lesson_ended" }
  | { type: "kicked"; participantId: string }
  | { type: "work_started" }
  | { type: "work_ended" }
  | { type: "time_changed" };

/** Заголовок с токеном телефона. */
export const TOKEN_HEADER = "x-testor-token";

// ── Работа ────────────────────────────────────────────────────────────────

export interface WorkSettings {
  /** Время на работу в минутах; null — без ограничения. */
  timerMinutes: number | null;
  shuffleQuestions: boolean;
  shuffleOptions: boolean;
}

export const DEFAULT_WORK_SETTINGS: WorkSettings = {
  timerMinutes: null,
  shuffleQuestions: false,
  shuffleOptions: false,
};

export interface Work {
  id: string;
  lessonId: string;
  title: string;
  settings: WorkSettings;
  questionCount: number;
  maxScore: number;
  startedAt: number;
  deadlineAt: number | null;
  endedAt: number | null;
}

/** in_progress — отвечает; submitted — сдал сам; closed — закрыта по таймеру или учителем. */
export type AttemptStatus = "in_progress" | "submitted" | "closed";

export interface AttemptProgress {
  participantId: string;
  status: AttemptStatus;
  answered: number;
  score: number | null;
}

/** Работа глазами ученика (в StudentState). */
export interface StudentWork {
  id: string;
  title: string;
  active: boolean;
  deadlineAt: number | null;
  myStatus: AttemptStatus | null;
}

/** Вопрос для телефона — без отметок правильных ответов. */
export interface PublicQuestion {
  id: string;
  type: QuestionType;
  text: string;
  imageId: string | null;
  points: number;
  options: { id: string; text: string; imageId: string | null }[];
}

/** Ответ POST /api/work/open. */
export interface WorkPayload {
  workId: string;
  title: string;
  deadlineAt: number | null;
  serverNow: number;
  questions: PublicQuestion[];
  /** Сохранённые ответы: id вопроса → id выбранных вариантов. */
  answers: Record<string, string[]>;
}
