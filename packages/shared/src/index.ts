export { ICON_PATHS, type IconName } from "./icons";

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
  /** Понятное название: «Wi‑Fi», «Кабель», «Точка доступа», «VPN»… */
  label: string;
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

/** Тип вопроса. */
export type QuestionType = "single" | "multiple" | "truefalse" | "short" | "matching" | "ordering" | "cloze" | "essay";

/** Подписи типов в выпадающем списке — в этом порядке. */
export const QUESTION_TYPES: { type: QuestionType; label: string }[] = [
  { type: "single", label: "Один ответ" },
  { type: "multiple", label: "Несколько ответов" },
  { type: "truefalse", label: "Верно / неверно" },
  { type: "short", label: "Краткий ответ" },
  { type: "matching", label: "Соответствие" },
  { type: "ordering", label: "Порядок" },
  { type: "cloze", label: "Пропуски в тексте" },
  { type: "essay", label: "Развёрнутый ответ" },
];

/** Настройки «краткого ответа» (Question.data). */
export interface ShortAnswerData {
  /** Верные записи: «0,5», «1/2», «половина». */
  answers: string[];
  /** Ответ обязан быть числом. */
  numeric: boolean;
  /** Допуск для числа; null — без допуска. */
  tolerance: number | null;
  /** Только точная запись: 0,5 — не 1/2. Числовой режим и допуск не действуют. */
  exact?: true;
}

export function shortData(q: { data: Record<string, unknown> }): ShortAnswerData {
  const d = q.data;
  return {
    answers: Array.isArray(d.answers) ? d.answers.map(String) : [],
    numeric: d.numeric === true,
    tolerance: typeof d.tolerance === "number" ? d.tolerance : null,
    ...(d.exact === true && { exact: true as const }),
  };
}

export interface PartItem {
  id: string;
  text: string;
  imageId: string | null;
}
export interface MatchingPair {
  id: string;
  left: string;
  leftImageId: string | null;
  right: string;
  rightImageId: string | null;
}
/** Настройки «соответствия» (Question.data): правый у пары имеет id пары, лишние — свои. */
export interface MatchingData {
  pairs: MatchingPair[];
  extras: PartItem[];
}
/** Настройки «порядка»: элементы в правильном порядке. */
export interface OrderingData {
  items: PartItem[];
}
/** Что видит телефон (правые и элементы — перемешаны). */
export interface MatchingParts {
  left: PartItem[];
  right: PartItem[];
  /** В разборе с верными ответами: какие пары верны. */
  results?: Record<string, boolean>;
}
export interface OrderingParts {
  items: PartItem[];
}

const str = (v: unknown) => (typeof v === "string" ? v : "");
const imgId = (v: unknown) => (typeof v === "string" && v ? v : null);
const partItem = (v: unknown): PartItem => {
  const o = (v ?? {}) as Record<string, unknown>;
  return { id: str(o.id), text: str(o.text), imageId: imgId(o.imageId) };
};

export function matchingData(q: { data: Record<string, unknown> }): MatchingData {
  const pairs = Array.isArray(q.data.pairs) ? q.data.pairs : [];
  const extras = Array.isArray(q.data.extras) ? q.data.extras : [];
  return {
    pairs: pairs.map((p) => {
      const o = (p ?? {}) as Record<string, unknown>;
      return {
        id: str(o.id),
        left: str(o.left),
        leftImageId: imgId(o.leftImageId),
        right: str(o.right),
        rightImageId: imgId(o.rightImageId),
      };
    }),
    extras: extras.map(partItem),
  };
}

export function orderingData(q: { data: Record<string, unknown> }): OrderingData {
  return { items: Array.isArray(q.data.items) ? q.data.items.map(partItem) : [] };
}

/** Пропуск в тексте: ввод (верные записи) или выбор из списка. */
export interface ClozeGap {
  id: string;
  kind: "input" | "select";
  answers: string[];
  options: PartItem[];
  /** id верного варианта у пропуска с выбором. */
  correct: string | null;
}
/** Настройки «пропусков»: passage с метками {{id}} и настройки каждого пропуска. */
export interface ClozeData {
  passage: string;
  gaps: ClozeGap[];
}
/** Настройки «развёрнутого ответа». */
export interface EssayData {
  maxLength: number;
}
export function essayData(q: { data: Record<string, unknown> }): EssayData {
  const n = typeof q.data.maxLength === "number" ? q.data.maxLength : 2000;
  return { maxLength: Math.min(5000, Math.max(1, Math.round(n))) };
}

/** Что видит телефон: без верных ответов. */
export interface ClozeParts {
  passage: string;
  gaps: { id: string; kind: "input" | "select"; options: PartItem[] }[];
}

export function clozeData(q: { data: Record<string, unknown> }): ClozeData {
  const gaps = Array.isArray(q.data.gaps) ? q.data.gaps : [];
  return {
    passage: str(q.data.passage),
    gaps: gaps.map((g) => {
      const o = (g ?? {}) as Record<string, unknown>;
      return {
        id: str(o.id),
        kind: o.kind === "select" ? "select" : "input",
        answers: Array.isArray(o.answers) ? o.answers.map(String) : [],
        options: Array.isArray(o.options) ? o.options.map(partItem) : [],
        correct: typeof o.correct === "string" ? o.correct : null,
      };
    }),
  };
}

/** Ответ ученика: id вариантов | текст | словарь (соответствие, пропуски — следующие этапы). */
export type Answer = string[] | string | Record<string, string>;

export function answerIsEmpty(a: Answer | undefined | null): boolean {
  if (a == null) return true;
  if (Array.isArray(a)) return a.length === 0;
  if (typeof a === "string") return !a.trim();
  return Object.values(a).every((v) => !v.trim());
}

/** Выбранные варианты (пусто для текстовых ответов). */
export const answerChoice = (a: Answer | undefined | null): string[] => (Array.isArray(a) ? a : []);
/** Текст ответа (пусто для выбора). */
export const answerText = (a: Answer | undefined | null): string => (typeof a === "string" ? a : "");

export interface AnswerOption {
  id: string;
  text: string;
  imageId: string | null;
  correct: boolean;
}

/** Подсказка по вопросу теста из журнала прошлых работ (команда `question_history`). */
export interface QuestionHistory {
  questionId: string;
  works: number;
  answered: number;
  correct: number;
  /** Развёрнутый ответ: средняя доля баллов, 0…1. */
  avgShare: number | null;
  lastAt: number;
  lastClass: string | null;
  changed: boolean;
}

/** Черновик теста: автосохранение несохранённых правок. */
export interface Draft {
  /** Путь файла теста или "new:<uuid>" для ещё не сохранённого. */
  key: string;
  title: string;
  savedAt: number;
  doc: TestDoc;
}
export interface DraftInfo {
  key: string;
  title: string;
  savedAt: number;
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

/** Сложность теста; "" — не указана. */
export type Difficulty = "basic" | "medium" | "hard" | "";

export const DIFFICULTY_LABEL: Record<Exclude<Difficulty, "">, string> = {
  basic: "базовый",
  medium: "средний",
  hard: "сложный",
};

export interface TestDoc {
  title: string;
  subject: string;
  author: string;
  /** Класс или параллель: «5», «5–6», «10 профиль». */
  gradeLevel: string;
  difficulty: Difficulty;
  createdAt: number;
  updatedAt: number;
  /** Параметры запуска работы по умолчанию. */
  settings: Record<string, unknown>;
  questions: Question[];
  /** Варианты теста; пусто — вариант один. Состав и порядок — `questionIds`, `questions` — общий список. */
  variants: Variant[];
  assets: Record<string, Asset>;
}

/** Вариант теста: свой набор заданий. */
export interface Variant {
  id: string;
  name: string;
  questionIds: string[];
}

/** Как раздавать варианты теста: все первый · по кругу в порядке входа · случайно. */
export type VariantMode = "off" | "circle" | "random";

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
  endedAt: number | null;
  /** Код урока в адресе: http://ip:port/КОД. Пустой — код не нужен. */
  joinCode: string;
}

/** absent — не подключался; online — на связи; offline — подписан, но связь пропала. */
export type Presence = "absent" | "online" | "offline";

/** Постоянный код кабинета: напечатанный QR-плакат, которым начинают уроки. */
export interface RoomCode {
  id: string;
  code: string;
  /** Подпись плаката, например «Кабинет 302». */
  label: string;
  createdAt: number;
  lastUsedAt: number | null;
}

export interface RosterEntry {
  studentId: string | null;
  participantId: string | null;
  name: string;
  presence: Presence;
  /** Работа ученика среди работ на пульте: начатая или выданная ему. */
  workId: string | null;
  /** Прогресс по этой работе. */
  progress: AttemptProgress | null;
  /** Сколько раз учитель напоминал («Проснись!») за урок. */
  warnings: number;
  /** Сколько из них телефон показал. */
  warningsShown: number | null;
  /** Ученик подтвердил, что телефон подготовлен. */
  ready: boolean;
}

/** Состояние урока для окна учителя (команда `lesson_view`). */
export interface LessonView {
  lesson: Lesson;
  /** Работы на пульте: идущие одновременно (или последние завершённые) — по порядку запуска. */
  works: Work[];
  entries: RosterEntry[];
  /** Проверка интернета; null — выключена. */
  internet: InternetCheck | null;
}

export interface InternetCheck {
  /** Проверка хоть раз сработала: иначе «ни у кого нет» может значить «адрес не отвечает». */
  confirmed: boolean;
  /** У скольких из начавших работу за всё её время был замечен интернет. */
  found: number;
  of: number;
}

/** Состояние для телефона ученика (GET /api/state). */
export interface StudentState {
  lesson: { id: string; mode: LessonMode; className: string | null } | null;
  /** wake — номер «Проснись!», которое телефон ещё не показал; после показа — POST /api/wake-shown с ним. */
  me: { participantId: string; name: string; wake: number | null } | null;
  /** Список класса для выбора себя (именной режим, пока ученик не подписан). */
  roster: { studentId: string; name: string; taken: boolean }[] | null;
  /** Идущая работа или последняя, в которой ученик участвовал. */
  work: StudentWork | null;
  /** Время программы учителя — по нему сверяется таймер. */
  serverNow: number;
  /** Урок идёт, но код в адресе устарел или его нет — отсканировать QR заново. */
  needCode: boolean;
}

export interface JoinRequest {
  lessonId: string;
  studentId?: string;
  name?: string;
  /** Код урока из адреса страницы. */
  code?: string | null;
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
  | { type: "wake_up"; participantId: string }
  | { type: "work_started" }
  | { type: "work_ended" }
  | { type: "time_changed" }
  | { type: "results_released" };

/** Заголовок с токеном телефона. */
export const TOKEN_HEADER = "x-testor-token";
/** Заголовок с кодом урока из адреса страницы. */
export const CODE_HEADER = "x-testor-code";

// ── Работа ────────────────────────────────────────────────────────────────

/** Всё — только после конца работы: immediate — само; manual — по кнопке учителя; never — не показывать. */
export type ResultsPolicy = "immediate" | "manual" | "never";

/** С какого процента ставится «3», «4», «5». */
export interface GradeScale {
  three: number;
  four: number;
  five: number;
}

export const DEFAULT_GRADE_SCALE: GradeScale = { three: 50, four: 70, five: 85 };

export interface WorkSettings {
  /** Время на работу в минутах; null — без ограничения. */
  timerMinutes: number | null;
  shuffleQuestions: boolean;
  shuffleOptions: boolean;
  results: ResultsPolicy;
  /** Показывать ли ученику правильные ответы в разборе. */
  showCorrect: boolean;
  /** Разбор с верными ответами — только когда работа закончилась. У новых работ сервер включает это всегда. */
  reviewAfterEnd?: boolean;
  gradeScale: GradeScale;
  /** Запрет перевыбора: ученик нажимает «Ответить», и ответ больше не меняется. */
  lockAnswers: boolean;
  /** Ученик может сохранить разбор картинкой. */
  allowDownload: boolean;
  /** Раздача вариантов теста (если их несколько). */
  variantMode: VariantMode;
  /** Адрес, по которому телефон проверяет, есть ли у него интернет; null — не проверять. */
  probeUrl?: string | null;
  /** Имя ученика узором поверх вопроса. */
  watermark?: boolean;
}

/** Адрес проверки интернета, пока учитель не вписал свой. Только HTTPS (решение Р1, docs/ai/PLAN.md). */
export const INTERNET_PROBE_URL = "https://vk.ru/favicon.ico";

export const DEFAULT_WORK_SETTINGS: WorkSettings = {
  timerMinutes: null,
  shuffleQuestions: false,
  shuffleOptions: false,
  results: "immediate",
  showCorrect: false,
  reviewAfterEnd: true,
  gradeScale: DEFAULT_GRADE_SCALE,
  lockAnswers: false,
  allowDownload: true,
  variantMode: "off",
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
  /** Учитель открыл результаты (для политики «по кнопке»). */
  resultsReleasedAt: number | null;
  /** Кому выдана: id учеников класса или участников урока; null — всем остальным;
   *  пустой список — тем, кто отсканирует QR-код работы. */
  assignees: string[] | null;
  /** Код работы в адресе: QR работы подключает сразу к ней. */
  joinCode: string;
}

/** in_progress — отвечает; submitted — сдал сам; closed — закрыта по таймеру или учителем. */
export type AttemptStatus = "in_progress" | "submitted" | "closed";

/** Оценка учителя за развёрнутый ответ. */
export interface Review {
  score: number;
  comment: string | null;
  reviewedAt: number;
}

/** Один развёрнутый ответ в очереди проверки (команда `review_queue`). */
export interface ReviewItem {
  participantId: string;
  name: string;
  questionId: string;
  number: number;
  questionText: string;
  points: number;
  answer: string;
  review: Review | null;
}

/** Observed page visibility, independent of network connection. */
export interface ActivitySummary { count: number; hiddenMs: number; hidden: boolean }

/** Один отрезок отсутствия: уход со страницы, обрыв связи или то и другое. */
export interface Episode {
  startedAt: number;
  /** null — ещё длится. */
  endedAt: number | null;
  /** По телефону; null — об уходе он не сообщал, был только обрыв. */
  hiddenMs: number | null;
  /** Уход мог длиться и столько: точного времени программа не знает. */
  hiddenMaxMs: number | null;
  /** Сколько не было связи — по наблюдению программы. */
  offlineMs: number | null;
  /** Во время отсутствия или сразу после него у телефона был интернет. */
  internet: boolean;
  /** Часы телефона расходятся со счётчиком страницы. */
  clockWrong: boolean;
  /** Уходы внутри эпизода: без связи их могло быть несколько. */
  leaves: number;
  longestMs: number;
  /** Номера вопросов в начале уходов, как их видел ученик. */
  questions: number[];
}

/** Уходы и обрывы связи для учителя. */
export interface Watch {
  /** Без коротких. */
  leaves: number;
  hiddenMs: number;
  /** Самый долгий уход. */
  longestMs: number;
  /** Предел событий исчерпан: новые уходы не записываются. */
  full: boolean;
  approximate: boolean;
  /** Перезагрузка страницы, переход между вкладками. */
  short: number;
  /** Обрывы, которые уходом не объясняются; длительность — за вычетом уходов. */
  gaps: number;
  offlineMs: number;
  /** Сбой сети: связь пропала почти у всех сразу. */
  networkMs: number;
  hiddenSince: number | null;
  offlineSince: number | null;
  /** Когда у телефона был интернет. */
  internet: { startedAt: number; ms: number; question: number | null }[];
  /** В разборе — все; в пульте и журнале — последние. */
  episodes: Episode[];
  /** Учитель сбрасывал подпись, пока работа шла; back — вход продолжившего. */
  resets: { at: number; back: number | null }[];
  /** Возможно, окно поверх страницы: слабый признак, никуда не засчитан. */
  blurs: { startedAt: number; ms: number; question: number | null }[];
}

export interface AttemptProgress {
  activity?: ActivitySummary;
  /** Только для учителя. */
  watch?: Watch | null;
  participantId: string;
  status: AttemptStatus;
  answered: number;
  /** Сколько данных ответов верны на сейчас — автопроверкой, без развёрнутых. */
  correct: number;
  /** Сколько данных ответов проверяются автоматически — знаменатель процента верных. */
  checkable: number;
  score: number | null;
  /** Оценка — когда работа проверена. */
  grade: number | null;
  /** Есть развёрнутые ответы, которые учитель ещё не оценил. */
  pendingReview: boolean;
  /** Вопросы, ответ на которые пришёл после конца работы и в балл не вошёл. */
  lateAnswers: number;
  /** Максимальный балл варианта этого ученика. */
  maxScore: number;
  /** Название варианта теста; null — вариант один. */
  variant: string | null;
}

/** Работа глазами ученика (в StudentState). */
export interface StudentWork {
  id: string;
  title: string;
  active: boolean;
  deadlineAt: number | null;
  myStatus: AttemptStatus | null;
  /** Можно запросить свой результат (GET /api/work/result). */
  resultsAvailable: boolean;
  results: ResultsPolicy;
  /** Можно сохранить разбор картинкой. */
  allowDownload: boolean;
  /** Работа сдана, но учитель ещё проверяет развёрнутые ответы. */
  pendingReview: boolean;
  /** Ответы, пришедшие после конца работы и не вошедшие в балл. */
  lateAnswers: number;
  /** Адрес проверки интернета, пока работа идёт. */
  probeUrl: string | null;
}

/** Вопрос для телефона — без отметок правильных ответов. */
export interface PublicQuestion {
  id: string;
  type: QuestionType;
  text: string;
  imageId: string | null;
  points: number;
  /** Данные типа без правильных ответов: краткий ответ — { numeric }. */
  data: Record<string, unknown>;
  options: { id: string; text: string; imageId: string | null }[];
}

/** Ответ POST /api/work/open. */
export interface WorkPayload {
  workId: string;
  title: string;
  /** Запрет перевыбора: кнопка «Ответить», после неё ответ не меняется. */
  lockAnswers: boolean;
  /** Показать имя ученика узором поверх вопроса. */
  watermark: boolean;
  deadlineAt: number | null;
  serverNow: number;
  questions: PublicQuestion[];
  /** Сохранённые ответы: id вопроса → ответ. */
  answers: Record<string, Answer>;
}

// ── Результаты ────────────────────────────────────────────────────────────

/** Разбор попытки: для ученика (GET /api/work/result) и учителя (команда `attempt_detail`). */
export interface AttemptReport {
  activity?: ActivitySummary;
  /** Только для учителя. */
  watch?: Watch | null;
  /** Сколько напоминаний телефон показал; телефону не сообщается. */
  warningsShown?: number | null;
  /** Сколько раз учитель напоминал ученику («Проснись!») за урок. */
  warnings: number;
  workId: string;
  title: string;
  name: string;
  status: AttemptStatus;
  score: number;
  maxScore: number;
  /** Название варианта теста; null — вариант один. */
  variant: string | null;
  percent: number;
  grade: number;
  /** Есть развёрнутые ответы, которые учитель ещё не оценил. */
  pendingReview: boolean;
  /** Сколько вопросов отвечено верно; заполняется даже без разбора. */
  right: number;
  /** Сколько вопросов в попытке; заполняется даже без разбора. */
  total: number;
  /** Сколько не хватило до следующей оценки; null — оценка уже максимальная. */
  nextGrade: NextGrade | null;
  /** Подробный разбор; пустой, если учитель его не включил. */
  questions: QuestionReport[];
  /** Разбор откроется, когда работа закончится; только для телефона. */
  reviewLater?: boolean;
  /** Ответы, пришедшие после конца работы; только у учителя. */
  late: LateReport[];
}

export interface LateReport {
  question: QuestionReport;
  receivedAt: number;
  /** К этому моменту ученик уже открывал разбор с верными ответами. */
  afterReport: boolean;
  /** К этому моменту разбор этой работы уже открывал кто-то из класса. */
  afterClassReport: boolean;
  /** С телефона, с которого ученика сбросили: ответ мог быть дан раньше сохранённого. */
  oldPhone: boolean;
  /** Какой телефон прислал: на один вопрос могли ответить несколько. */
  senderId: string;
  /** Через сколько после конца попытки пришёл ответ. */
  delayMs: number;
  /** Решение учителя в прежней версии; у новых — null, в балл не входит. */
  accepted: boolean | null;
}

/** Пометка «До «4» не хватило …» под результатом. */
export interface NextGrade {
  /** Оценка, до которой не хватило. */
  grade: number;
  /** Не хватило баллов до порога этой оценки. */
  missingPoints: number;
  /** Если все вопросы по 1 баллу — сколько правильных ответов не хватило. */
  missingAnswers: number | null;
}

export interface QuestionReport {
  /** Номер в порядке, в котором вопрос видел ученик. */
  number: number;
  id: string;
  type: QuestionType;
  text: string;
  imageId: string | null;
  points: number;
  earned: number;
  answered: boolean;
  /** Полный балл; часть баллов за развёрнутый ответ — см. `verdict`. */
  isCorrect: boolean;
  /** Ответ ученика как есть; null — без ответа. */
  given: Answer | null;
  /** Верные записи краткого ответа; null — скрыто или у вопроса есть варианты. */
  key: string[] | Record<string, string> | null;
  /** Состав вопроса, как его видел ученик (соответствие, порядок). */
  parts: MatchingParts | OrderingParts | ClozeParts | null;
  /** Оценка учителя за развёрнутый ответ. */
  review: Review | null;
  /** Развёрнутый ответ ждёт проверки. */
  pending: boolean;
  options: {
    id: string;
    text: string;
    imageId: string | null;
    chosen: boolean;
    /** null — правильность скрыта от ученика. */
    correct: boolean | null;
  }[];
}

export type Verdict = "right" | "partial" | "pending" | "wrong";

/** Как отметить вопрос в разборе: непроверенный развёрнутый ответ — не ошибка. */
export const verdict = (q: Pick<QuestionReport, "isCorrect" | "earned" | "pending">): Verdict =>
  q.pending ? "pending" : q.isCorrect ? "right" : q.earned > 0 ? "partial" : "wrong";

/** Знак для «частично» и «ждёт проверки»; у верных и неверных — свои значки. */
export const VERDICT_SIGN = { partial: "±", pending: "?" };
export const VERDICT_TEXT: Record<Verdict, string> = { right: "верно", partial: "частично", pending: "ждёт проверки", wrong: "неверно" };

/** Сводка по вопросу работы (команда `work_stats`). */
export interface QuestionStat {
  number: number;
  id: string;
  type: QuestionType;
  text: string;
  points: number;
  attempts: number;
  answered: number;
  correct: number;
  options: { id: string; text: string; correct: boolean; chosen: number }[];
  /** Развёрнутый ответ: сколько ответов оценено и средний балл. */
  reviewed: number;
  avgScore: number | null;
  /** Сдано, но не оценено; кто ещё пишет — не в счёт. */
  waiting: number;
  /** Частые неверные текстовые ответы. */
  wrongAnswers: { text: string; count: number }[];
}

export const formatScore = (n: number) => (Number.isInteger(n) ? String(n) : n.toFixed(1).replace(".", ","));

// ── Журнал работ ──────────────────────────────────────────────────────────

export interface WorkSummary {
  work: Work;
  subject: string;
  /** Сколько учеников открыли работу. */
  participants: number;
  /** Сколько сдали или были закрыты по времени. */
  finished: number;
  /** Без работ, которые ждут проверки. */
  avgPercent: number | null;
  /** Сколько учеников ждут проверки развёрнутых ответов. */
  pending: number;
  /** У скольких учеников есть ответы после конца работы, не вошедшие в балл. */
  late: number;
}

export interface LessonSummary {
  lesson: Lesson;
  works: WorkSummary[];
}

/** Журнал класса «ученики × работы» — как в бумажном журнале. */
export interface ClassJournal {
  /** «5А»; null — работы уроков без класса (открытые уроки). */
  className: string | null;
  rows: JournalStudent[];
  /** Работы класса по порядку проведения; группировка по дню — на интерфейсе. */
  columns: JournalColumn[];
  cells: JournalCell[];
}

export interface JournalStudent {
  /** Ученик из списка класса; для открытых уроков — имя-идентификатор. */
  id: string;
  name: string;
  /** Удалён из списка класса: строка есть, только если он писал работы. */
  removed: boolean;
}

/** Класс во вкладках журнала; удалённый остаётся, пока в журнале есть его работы. */
export interface JournalClass {
  id: string;
  name: string;
  removed: boolean;
}

export interface JournalColumn {
  workId: string;
  startedAt: number;
  title: string;
  subject: string;
}

/** Итог попытки ученика по работе; у не писавших клетки нет. */
export interface JournalCell {
  rowId: string;
  workId: string;
  /** Попытка ученика в этой работе — для открытия разбора из клетки. */
  participantId: string;
  grade: number | null;
  score: number | null;
  percent: number | null;
  status: AttemptStatus;
  pendingReview: boolean;
  /** Вопросы, ответ на которые пришёл после конца работы и в балл не вошёл. */
  lateAnswers: number;
  variant: string | null;
}

export interface ResultRow {
  activity?: ActivitySummary;
  /** Только для учителя. */
  watch?: Watch | null;
  participantId: string;
  /** Ученик из списка класса; null — имя введено вручную (открытый урок). */
  studentId: string | null;
  name: string;
  status: AttemptStatus;
  answered: number;
  score: number | null;
  percent: number | null;
  grade: number | null;
  pendingReview: boolean;
  /** Вопросы, ответ на которые пришёл после конца работы и в балл не вошёл. */
  lateAnswers: number;
  /** Баллы за каждый вопрос в порядке исходного теста. */
  variant: string | null;
  perQuestion: number[];
  /** Максимум за каждый вопрос варианта ученика. */
  perQuestionMax: number[];
  /** Какие из этих вопросов ждут проверки учителем. */
  perQuestionPending: boolean[];
}

export interface WorkResults {
  work: Work;
  subject: string;
  lesson: Lesson;
  rows: ResultRow[];
  /** Именной урок: ученики класса, которые не писали работу. */
  absent: string[];
  questionPoints: number[];
}

// ── Библиотека тестов ─────────────────────────────────────────────────────

export interface TestUsage {
  /** Сколько раз тест проводился как работа. */
  count: number;
  lastAt: number | null;
  lastClass: string | null;
}

export interface LibraryItem {
  path: string;
  title: string;
  subject: string;
  gradeLevel: string;
  difficulty: Difficulty;
  questionCount: number;
  /** Сколько вариантов у теста (1 — без вариантов). */
  variantCount: number;
  updatedAt: number;
  usage: TestUsage;
}
export * from "./math";
export * from "./review";
export * from "./cloze";

/** Код урока, работы или кабинета из адреса страницы. То же правило — `clean_room_code` в `lessons.rs`. */
export function codeFromAddress(pathname: string, search: string): string | null {
  const isCode = (s: string | null) => !!s && /^[A-Za-z0-9]{3,10}$/.test(s);
  const path = pathname.replace(/^\/+|\/+$/g, "");
  const query = new URLSearchParams(search).get("k");
  return isCode(path) ? path : isCode(query) ? query : null;
}
