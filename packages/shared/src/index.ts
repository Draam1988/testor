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
