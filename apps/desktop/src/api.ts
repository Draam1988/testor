// Обёртки над командами Tauri (Rust-часть).
import { invoke } from "@tauri-apps/api/core";
import type {
  AddStudentsResult,
  Draft,
  DraftInfo,
  AttemptReport,
  ClassJournal,
  LessonSummary,
  LibraryItem,
  QuestionHistory,
  QuestionStat,
  ReviewItem,
  WorkResults,
  Lesson,
  LessonMode,
  LessonView,
  RecentTest,
  RoomCode,
  JournalClass,
  SchoolClass,
  ServerInfo,
  Student,
  TestDoc,
  Work,
  WorkSettings,
} from "@testor/shared";

/** Почему программа не смогла начать работу: журнал повреждён, создан новой версией или другой сбой. */
export interface StartupProblem {
  kind: "damaged" | "newer" | "other";
  message: string;
  folder: string;
}
export const startupProblem = () => invoke<StartupProblem | null>("startup_problem");
export const startupRetry = () => invoke<StartupProblem | null>("startup_retry");
export const startupNewJournal = () => invoke<StartupProblem | null>("startup_new_journal");
/** Копия журнала; made — по часам компьютера, без часового пояса. */
export interface JournalCopy {
  name: string;
  made: string;
  kind: "daily" | "before_update" | "before_restore" | "before_delete" | "old_journal";
  size: number;
  classes: number;
  lessons: number;
}
export interface JournalCopies {
  list: JournalCopy[];
  /** Сколько копий не открылось: повреждены или созданы более новой программой. */
  unreadable: number;
  /** Почему не удалась последняя ежедневная копия. */
  failure: string | null;
}
export const backupsList = () => invoke<JournalCopies>("backups_list");
export const backupRestore = (name: string) => invoke<StartupProblem | null>("backup_restore", { name });
export const openDataFolder = () => invoke<void>("open_data_folder");

/** Засчитать (или нет) ответы, пришедшие после конца работы. */
export const lateAnswerDecide = (workId: string, participantId: string, questionId: string, senderId: string, accept: boolean, seenUntil: number) =>
  invoke<void>("late_answer_decide", { workId, participantId, decision: { questionId, senderId, accept, seenUntil } });

export const serverInfo = () => invoke<ServerInfo>("server_info");
export const qrSvg = (text: string) => invoke<string>("qr_svg", { text });

// Тесты
export const testOpen = (path: string) => invoke<TestDoc>("test_open", { path });
export const testSave = (path: string, doc: TestDoc) => invoke<TestDoc>("test_save", { path, doc });
export const xlsxExport = (doc: TestDoc, path: string) => invoke<void>("xlsx_export", { doc, path });
export const xlsxImport = (path: string) => invoke<{ doc: TestDoc; warnings: string[] }>("xlsx_import", { path });
export const questionHistory = (path: string, doc: TestDoc) => invoke<QuestionHistory[]>("question_history", { path, doc });

// Черновики
export const draftSave = (draft: Draft) => invoke<void>("draft_save", { draft });
export const draftLoad = (key: string) => invoke<Draft | null>("draft_load", { key });
export const draftRemove = (key: string) => invoke<void>("draft_remove", { key });
export const draftsNew = () => invoke<DraftInfo[]>("drafts_new");
export const testDelete = (path: string) => invoke<void>("test_delete", { path });
export const recentList = () => invoke<RecentTest[]>("recent_list");
export const recentRemove = (path: string) => invoke<void>("recent_remove", { path });
export const testsDir = () => invoke<string>("tests_dir");
export const libraryList = () => invoke<LibraryItem[]>("library_list");

// Журнал: классы и ученики
export const classesList = () => invoke<SchoolClass[]>("classes_list");
export const classCreate = (name: string) => invoke<SchoolClass>("class_create", { name });
export const classRename = (id: string, name: string) => invoke<void>("class_rename", { id, name });
export const classDelete = (id: string) => invoke<void>("class_delete", { id });
export const studentsList = (classId: string) => invoke<Student[]>("students_list", { classId });
export const studentsAdd = (classId: string, names: string[]) =>
  invoke<AddStudentsResult>("students_add", { classId, names });
export const studentRename = (id: string, name: string) => invoke<void>("student_rename", { id, name });
export const studentDelete = (id: string) => invoke<void>("student_delete", { id });

// Урок
export const lessonStart = (mode: LessonMode, classId: string | null, roomCodeId: string | null = null) =>
  invoke<Lesson>("lesson_start", { mode, classId, roomCodeId });
export const lessonEnd = () => invoke<void>("lesson_end");
export const lessonNewCode = () => invoke<string>("lesson_new_code");
/** Идёт ли урок — без чтения всего пульта. */
export const lessonLive = () => invoke<LessonView["lesson"] | null>("lesson_live");
export const lessonView = () => invoke<LessonView | null>("lesson_view");
/** startOverWork — под этим именем писал другой ученик: эта работа в итоги не войдёт. */
export const participantRemove = (participantId: string, startOverWork: string | null) =>
  invoke<void>("participant_remove", { participantId, startOverWork });
export const participantWakeUp = (participantId: string) => invoke<void>("participant_wake_up", { participantId });

// Коды кабинетов: постоянные QR-плакаты, которыми начинают уроки
export const roomCodesList = () => invoke<RoomCode[]>("room_codes_list");
export const roomCodeCreate = (label: string, code: string | null) =>
  invoke<RoomCode>("room_code_create", { label, code });
export const roomCodeRename = (id: string, label: string) => invoke<void>("room_code_rename", { id, label });
export const roomCodeDelete = (id: string) => invoke<void>("room_code_delete", { id });

// Работа
export const workStart = (
  doc: TestDoc,
  sourcePath: string | null,
  settings: WorkSettings,
  assignees: string[] | null,
  /** Новый урок; insteadOf — идущий, который при этом завершится (не запустилась работа — продолжится). */
  newLesson: { mode: LessonMode; classId: string | null; roomCodeId: string | null; insteadOf: string | null } | null,
) => invoke<Work>("work_start", { doc, sourcePath, settings, assignees, newLesson });
export const workEnd = (workId: string) => invoke<void>("work_end", { workId });
export const workExtend = (workId: string, minutes: number) => invoke<void>("work_extend", { workId, minutes });
export const workNewCode = (workId: string) => invoke<string>("work_new_code", { workId });
export const workReleaseResults = (workId: string) => invoke<void>("work_release_results", { workId });
export const workStats = (workId: string) => invoke<QuestionStat[]>("work_stats", { workId });
export const reviewQueue = (workId: string) => invoke<ReviewItem[]>("review_queue", { workId });
export const reviewAnswer = (workId: string, participantId: string, questionId: string, score: number | null, comment: string | null) =>
  invoke<void>("review_answer", { workId, participantId, questionId, score, comment });
export const attemptDetail = (workId: string, participantId: string) =>
  invoke<AttemptReport>("attempt_detail", { workId, participantId });

// Журнал работ
export const historyOverview = () => invoke<LessonSummary[]>("history_overview");
export const historyClasses = () => invoke<JournalClass[]>("history_classes");
export const historyClass = (classId: string | null) => invoke<ClassJournal>("history_class", { classId });
export const historyWork = (workId: string) => invoke<WorkResults>("history_work", { workId });
export const historyExportXlsx = (workId: string, started: string, path: string) =>
  invoke<void>("history_export_xlsx", { workId, started, path });
export const historyExportClassXlsx = (
  classId: string | null,
  works: { workId: string; timezoneOffsetMinutes: number }[],
  path: string,
) => invoke<void>("history_export_class_xlsx", { classId, works, path });
export const historyDeleteWork = (workId: string) => invoke<void>("history_delete_work", { workId });
export const historyDeleteLesson = (lessonId: string) => invoke<void>("history_delete_lesson", { lessonId });
export const historyClear = (olderThanDays: number | null) => invoke<number>("history_clear", { olderThanDays });

// Файлы, открытые двойным щелчком
export const takeOpenedFiles = () => invoke<string[]>("take_opened_files");
