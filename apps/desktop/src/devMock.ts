// Заглушка Tauri для разработки интерфейса в обычном браузере (pnpm dev → http://localhost:1420).
// Подключается только в режиме разработки и только вне окна Tauri; в сборку не попадает.
import type { RecentTest, SchoolClass, Student, TestDoc } from "@testor/shared";

const files = new Map<string, TestDoc>();
let recent: RecentTest[] = [];
const drafts = new Map<string, any>();
let callbackId = 0;
const classes: (SchoolClass & { archived?: boolean })[] = [];
const students: (Student & { archived?: boolean })[] = [];
let lesson: any = null;
let work: any = null;
let works: any[] = [];
let reviews: any[] = [
  { participantId: "p2", name: "Петрова Анна", questionId: "q9", number: 2, questionText: "Объясните, как сложить дроби", points: 3, answer: "Приводим к общему знаменателю,\nпотом складываем числители.", review: null },
  { participantId: "p1", name: "Иванов Иван", questionId: "q9", number: 2, questionText: "Объясните, как сложить дроби", points: 3, answer: "Складываем верх и низ.", review: { score: 1, comment: "Неверно", reviewedAt: 1 } },
];
const participants: { id: string; studentId: string | null; name: string; presence: string; warnings: number }[] = [];
const lateDecisions: Record<string, boolean> = {};
const roomCodes: { id: string; code: string; label: string; createdAt: number; lastUsedAt: number | null }[] = [];
const key = (n: string) => n.toLowerCase().replace(/ё/g, "е");
const clean = (n: string) => n.trim().replace(/\s+/g, " ");

/** Имитация уходов и косвенных признаков: по строке каждого вида. */
const mockWatch = (offline: boolean) => {
  const t = Date.now() - 600_000;
  const base = { hiddenMaxMs: null, offlineMs: null, internet: false, clockWrong: false, leaves: 1, longestMs: 14_000, questions: [2] };
  return {
    leaves: 3, hiddenMs: 50_000, longestMs: 22_000, approximate: true, short: 1, gaps: 1, offlineMs: 40_000, networkMs: 60_000, full: false,
    hiddenSince: null, offlineSince: offline ? Date.now() - 45_000 : null,
    internet: offline ? [] : [{ startedAt: t + 200_000, ms: 24_000, question: 3 }],
    resets: [{ at: t + 400_000, back: t + 430_000 }],
    blurs: [{ startedAt: t + 90_000, ms: 6000, question: 2 }],
    episodes: [
      { ...base, startedAt: t, endedAt: t + 14_000, hiddenMs: 14_000 },
      { ...base, startedAt: t + 150_000, endedAt: t + 164_000, hiddenMs: 14_000, internet: !offline, questions: [3] },
      { ...base, startedAt: t + 260_000, endedAt: t + 300_000, hiddenMs: null, offlineMs: 40_000, leaves: 0, questions: [] },
      { ...base, startedAt: t + 320_000, endedAt: t + 342_000, hiddenMs: 22_000, leaves: 2, longestMs: 12_000, questions: [2, 3], hiddenMaxMs: 317_000, offlineMs: 295_000, clockWrong: true },
    ],
  };
};

const handlers: Record<string, (args: any) => unknown> = {
  // Экран сбоя запуска: http://localhost:1420/?startup=damaged|newer|other
  startup_problem: () => {
    const kind = new URLSearchParams(location.search).get("startup");
    return kind ? { kind, message: "Ошибка базы данных: file is not a database", folder: "/Users/demo/Library/ru.testor.app" } : null;
  },
  startup_retry: () => null,
  startup_new_journal: () => null,
  open_data_folder: () => {},
  backups_list: () => ({ unreadable: 1, failure: null, list: [
    { name: "a", made: "2026-12-24T14:20:00", kind: "daily", size: 14_200_000, classes: 6, lessons: 41 },
    { name: "b", made: "2026-12-23T15:05:00", kind: "daily", size: 13_900_000, classes: 6, lessons: 39 },
    { name: "c", made: "2026-12-20T09:00:00", kind: "before_update", size: 600_000, classes: 5, lessons: 1 },
  ] }),
  backup_restore: () => null,
  server_info: () => ({
    port: 8765,
    addresses: [{ iface: "en0", label: "Wi‑Fi", ip: "192.168.1.73", url: "http://192.168.1.73:8765" }],
  }),
  qr_svg: () =>
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#ddd"/><text x="1" y="6" font-size="2">QR</text></svg>',
  tests_dir: () => "/Users/demo/Documents/Тестор",
  library_list: () => [
    ...[...files.entries()].map(([path, d]) => ({
      path, title: d.title, subject: d.subject, gradeLevel: d.gradeLevel ?? "", difficulty: d.difficulty ?? "",
      questionCount: d.questions.length, updatedAt: d.updatedAt, usage: { count: 0, lastAt: null, lastClass: null },
    })),
    { path: "/d/Дроби.test", title: "Дроби: сложение", subject: "Математика", gradeLevel: "5", difficulty: "basic", questionCount: 10, updatedAt: 3, usage: { count: 2, lastAt: Date.now() - 86400000, lastClass: "5А" } },
    { path: "/d/Уравнения.test", title: "Линейные уравнения", subject: "Математика", gradeLevel: "7", difficulty: "hard", questionCount: 12, updatedAt: 2, usage: { count: 0, lastAt: null, lastClass: null } },
    { path: "/d/Клетка.test", title: "Строение клетки", subject: "Биология", gradeLevel: "5", difficulty: "medium", questionCount: 8, updatedAt: 1, usage: { count: 1, lastAt: Date.now() - 5 * 86400000, lastClass: null } },
    { path: "/d/Present.test", title: "Present Simple", subject: "Английский", gradeLevel: "6", difficulty: "", questionCount: 15, updatedAt: 0, usage: { count: 0, lastAt: null, lastClass: null } },
  ],
  test_delete: ({ path }) => {
    files.delete(path);
    recent = recent.filter((r) => r.path !== path);
  },
  recent_list: () => recent,
  recent_remove: ({ path }) => {
    recent = recent.filter((r) => r.path !== path);
  },
  test_open: ({ path }) => {
    const doc = files.get(path);
    if (doc) return doc;
    if (path.startsWith("/d/")) {
      return {
        title: path.slice(3, -5), subject: "Математика", author: "", gradeLevel: "5", difficulty: "basic",
        createdAt: 1, updatedAt: 1, settings: {}, assets: {}, variants: [],
        questions: [{ id: "q1", type: "single", text: "2+2?", imageId: null, points: 1, data: {}, options: [
          { id: "a", text: "4", imageId: null, correct: true }, { id: "b", text: "5", imageId: null, correct: false }] }],
      };
    }
    throw "Файл не найден";
  },
  test_save: ({ path, doc }) => {
    const now = Date.now();
    const saved = { ...doc, createdAt: doc.createdAt || now, updatedAt: now };
    files.set(path, saved);
    recent = [{ path, title: saved.title, openedAt: now, exists: true }, ...recent.filter((r) => r.path !== path)];
    return saved;
  },
  classes_list: () =>
    classes
      .filter((c) => !c.archived)
      .map((c) => ({ ...c, studentCount: students.filter((s) => s.classId === c.id && !s.archived).length }))
      .sort((a, b) => a.name.localeCompare(b.name, "ru", { numeric: true })),
  class_create: ({ name }) => {
    name = clean(name);
    if (!name) throw "Введите название класса";
    if (classes.some((c) => !c.archived && key(c.name) === key(name))) throw `Класс «${name}» уже есть`;
    const c = { id: crypto.randomUUID(), name, studentCount: 0 };
    classes.push(c);
    return c;
  },
  class_rename: ({ id, name }) => {
    classes.find((c) => c.id === id)!.name = clean(name);
  },
  class_delete: ({ id }) => {
    classes.find((c) => c.id === id)!.archived = true;
  },
  students_list: ({ classId }) =>
    students.filter((s) => s.classId === classId && !s.archived).sort((a, b) => key(a.name).localeCompare(key(b.name))),
  students_add: ({ classId, names }) => {
    const added: Student[] = [];
    const skipped: string[] = [];
    for (const raw of names as string[]) {
      const name = clean(raw);
      if (!name) continue;
      if (students.some((s) => s.classId === classId && !s.archived && key(s.name) === key(name))) {
        skipped.push(name);
        continue;
      }
      const st = { id: crypto.randomUUID(), classId, name };
      students.push(st);
      added.push(st);
    }
    return { added, skipped };
  },
  student_rename: ({ id, name }) => {
    students.find((s) => s.id === id)!.name = clean(name);
  },
  student_delete: ({ id }) => {
    students.find((s) => s.id === id)!.archived = true;
  },
  lesson_live: () => lesson ?? null,
  lesson_view: () => {
    if (!lesson) return null;
    let entries;
    if (lesson.mode === "named") {
      entries = students
        .filter((s) => s.classId === lesson.classId && !s.archived)
        .sort((a, b) => key(a.name).localeCompare(key(b.name)))
        .map((s) => {
          const p = participants.find((p) => p.studentId === s.id);
          return { studentId: s.id, participantId: p?.id ?? null, name: s.name, presence: p?.presence ?? "absent", warnings: p?.warnings ?? 0, warningsShown: 0, ready: p?.presence === "online" };
        });
    } else {
      entries = participants.map((p) => ({ studentId: null, participantId: p.id, name: p.name, presence: p.presence, warnings: p.warnings, warningsShown: 0, ready: true }));
    }
    // имитация прогресса: первый сдал, второй отвечает
    const workOf = (e: any) =>
      works.find((w) => w.assignees?.includes(e.studentId ?? e.participantId)) ?? works.find((w) => !w.assignees);
    entries = entries.map((e: any, i: number) => ({
      ...e,
      workId: workOf(e)?.id ?? null,
      progress:
        workOf(e) && e.participantId
          ? i % 2 === 0
            ? { participantId: e.participantId, maxScore: workOf(e).maxScore, correct: 1, checkable: 1, pendingReview: 0, lateAnswers: i === 2 ? 1 : 0, variant: null, status: "submitted", answered: workOf(e).questionCount, score: workOf(e).maxScore - 1, grade: 4 }
            : { participantId: e.participantId, maxScore: workOf(e).maxScore, pendingReview: 0, lateAnswers: 0, variant: null, status: "in_progress", answered: 1, correct: i % 4 === 1 ? 0 : 1, checkable: 1, score: null, grade: null }
          : null,
    }));
    entries.forEach((e: any) => { if (e.progress) e.progress.watch = mockWatch(e.presence === "offline"); });
    return { lesson, works, entries, internet: works.length ? { confirmed: true, found: 1, of: entries.length } : null };
  },
  work_start: ({ doc, settings, assignees, newLesson }) => {
    if (lesson && newLesson && newLesson.insteadOf !== lesson.id) throw "Урок уже идёт. Откройте запуск ещё раз: можно раздать работу в нём или начать новый";
    if (lesson && newLesson) handlers.lesson_end({});
    if (!lesson) handlers.lesson_start(newLesson);
    if (!assignees && works.some((w) => !w.endedAt && !w.assignees)) throw "Работа для всех уже идёт";
    if (works.every((w) => w.endedAt)) works = [];
    const now = Date.now();
    work = {
      id: crypto.randomUUID(),
      lessonId: lesson.id,
      title: doc.title || "Без названия",
      settings,
      questionCount: doc.questions.length,
      maxScore: doc.questions.reduce((s: number, q: any) => s + q.points, 0),
      startedAt: now,
      deadlineAt: settings.timerMinutes ? now + settings.timerMinutes * 60_000 : null,
      endedAt: null,
      resultsReleasedAt: null,
      assignees: assignees ?? null,
      joinCode: Math.random().toString(36).slice(2, 7).toUpperCase(),
      doc,
    };
    works.push(work);
    return work;
  },
  work_release_results: () => {
    if (work) work.resultsReleasedAt = Date.now();
  },
  draft_save: ({ draft }) => void drafts.set(draft.key, draft),
  draft_load: ({ key }) => drafts.get(key) ?? null,
  draft_remove: ({ key }) => void drafts.delete(key),
  drafts_new: () =>
    [...drafts.values()]
      .filter((d) => d.key.startsWith("new:"))
      .map(({ key, title, savedAt }) => ({ key, title, savedAt })),
  question_history: () => [],
  xlsx_export: () => undefined,
  xlsx_import: () => ({ doc: { title: "Импорт", subject: "", author: "", gradeLevel: "", difficulty: "", createdAt: 0, updatedAt: 0, settings: {}, questions: [], variants: [], assets: {} }, warnings: [] }),
  review_queue: () => reviews,
  review_answer: ({ participantId, score, comment }) => {
    reviews = reviews.map((r: any) => (r.participantId === participantId ? { ...r, review: score === null ? null : { score, comment, reviewedAt: Date.now() } } : r));
  },
  work_stats: () =>
    work.doc.questions.map((q: any, i: number) => ({
      number: i + 1,
      id: q.id,
      type: q.type,
      text: q.text,
      points: q.points,
      attempts: 2,
      answered: 2,
      correct: i % 2 ? 0 : 2,
      options: q.options.map((o: any, k: number) => ({ id: o.id, text: o.text, correct: o.correct, chosen: k === 0 ? 2 : 0 })),
      wrongAnswers: q.type === "short" ? [{ text: "0,25", count: 2 }] : [],
      reviewed: q.type === "essay" ? 1 : 0,
      avgScore: q.type === "essay" ? q.points / 2 : null,
      waiting: q.type === "essay" ? 1 : 0,
    })),
  late_answer_decide: ({ decision: { questionId, senderId, accept } }) => {
    lateDecisions[questionId + senderId] = accept;
  },
  attempt_detail: ({ participantId }) => {
    const p = participants.find((p) => p.id === participantId);
    return {
      workId: work.id,
      title: work.title,
      name: p?.name ?? "?",
      // Как в списке: каждый второй ещё пишет.
      status: !work.endedAt && participants.indexOf(p!) % 2 ? "in_progress" : "submitted",
      score: work.maxScore - 1,
      maxScore: work.maxScore,
      percent: (100 * (work.maxScore - 1)) / work.maxScore,
      grade: 4,
      warnings: p?.warnings ?? 0,
      watch: mockWatch(p?.presence === "offline"),
      // Поздний ответ на первый вопрос заменил бы данный вовремя, на второй — новый.
      late: work.doc.questions.slice(0, 2).map((q: any, i: number) => ({
        receivedAt: Date.now(),
        delayMs: (i + 1) * 45 * 60_000,
        afterReport: i === 0,
        afterClassReport: true,
        oldPhone: true,
        senderId: "old",
        accepted: lateDecisions[q.id + "old"] ?? null,
        question: {
          number: i + 1, id: q.id, type: q.type, text: q.text, imageId: null, points: q.points, earned: 0, answered: true,
          isCorrect: false, review: null, pending: false, parts: null, given: null, key: null,
          options: q.options.map((o: any, k: number) => ({ id: o.id, text: o.text, imageId: null, chosen: k === 1, correct: o.correct })),
        },
      })),
      questions: work.doc.questions.map((q: any, i: number) => ({
        number: i + 1,
        id: q.id,
        type: q.type,
        text: q.text,
        imageId: null,
        points: q.points,
        earned: i === 0 ? q.points : 0,
        answered: i === 0,
        isCorrect: i === 0,
        review: null,
        pending: false,
        parts: null,
        given: q.type === "short" ? "0,25" : null,
        key: q.type === "short" ? q.data?.answers ?? [] : null,
        options: q.options.map((o: any, k: number) => ({ id: o.id, text: o.text, imageId: null, chosen: k === 0, correct: o.correct })),
      })),
    };
  },
  work_new_code: ({ workId }) => {
    const w = works.find((w) => w.id === workId);
    if (w) w.joinCode = Math.random().toString(36).slice(2, 7).toUpperCase();
    return w?.joinCode;
  },
  work_end: ({ workId }) => {
    const w = works.find((w) => w.id === workId);
    if (w) w.endedAt = Date.now();
  },
  work_extend: ({ workId, minutes }) => {
    const w = works.find((w) => w.id === workId);
    if (w?.deadlineAt) w.deadlineAt += minutes * 60_000;
  },
  lesson_start: ({ mode, classId, roomCodeId }) => {
    const c = classes.find((c) => c.id === classId);
    const rc = roomCodes.find((rc) => rc.id === roomCodeId);
    if (rc) rc.lastUsedAt = Date.now();
    lesson = { joinCode: rc ? rc.code : "K7QX2", id: crypto.randomUUID(), mode, classId: mode === "named" ? classId : null, className: mode === "named" ? c?.name : null, startedAt: Date.now() };
    participants.length = 0;
    // имитация: часть класса подключилась
    if (mode === "named") {
      students.filter((s) => s.classId === classId).slice(0, 5).forEach((s, i) =>
        participants.push({ id: crypto.randomUUID(), studentId: s.id, name: s.name, presence: i === 1 ? "offline" : "online", warnings: 0 }),
      );
    } else {
      for (const name of ["Абрамов Илья", "Белова Дарья", "Сидоров Олег", "Фомина Ксения"])
        participants.push({ id: crypto.randomUUID(), studentId: null, name, presence: "online", warnings: 0 });
    }
    return lesson;
  },
  lesson_new_code: () => {
    lesson.joinCode = Math.random().toString(36).slice(2, 7).toUpperCase();
    return lesson.joinCode;
  },
  room_codes_list: () => [...roomCodes].sort((a, b) => a.label.localeCompare(b.label)),
  room_code_create: ({ label, code }) => {
    const cleanLabel = clean(label ?? "");
    if (!cleanLabel) throw "Напишите подпись, например «Кабинет 302»";
    const normalized = code?.trim().toUpperCase();
    if (normalized) {
      if (!/^[A-Z0-9]{3,10}$/.test(normalized)) throw "Код — из латинских букв и цифр, от 3 до 10 знаков, без пробелов";
      if (roomCodes.some((rc) => rc.code === normalized)) throw "Такой код уже есть";
    }
    const rc = {
      id: crypto.randomUUID(),
      code: normalized ?? Math.random().toString(36).slice(2, 7).toUpperCase().replace(/[01IL]/g, "X"),
      label: cleanLabel,
      createdAt: Date.now(),
      lastUsedAt: null,
    };
    roomCodes.push(rc);
    return rc;
  },
  room_code_rename: ({ id, label }) => {
    const rc = roomCodes.find((rc) => rc.id === id);
    if (!rc) throw "Код не найден";
    const cleanLabel = clean(label ?? "");
    if (!cleanLabel) throw "Напишите подпись, например «Кабинет 302»";
    rc.label = cleanLabel;
  },
  room_code_delete: ({ id }) => {
    const i = roomCodes.findIndex((rc) => rc.id === id);
    if (i >= 0) roomCodes.splice(i, 1);
  },
  lesson_end: () => {
    lesson = null;
    works = [];
    work = null;
  },
  participant_remove: ({ participantId }) => {
    const i = participants.findIndex((p) => p.id === participantId);
    if (i >= 0) participants.splice(i, 1);
  },
  participant_wake_up: ({ participantId }) => {
    const p = participants.find((p) => p.id === participantId);
    if (p) p.warnings += 1;
  },
  history_overview: () =>
    lesson && work
      ? [{ lesson: { ...lesson, endedAt: null }, works: [{ work, subject: work.doc.subject.trim(), participants: 3, finished: 2, pending: 0, late: 1, avgPercent: 72.5 }] }]
      : [],
  history_classes: () => [...classes.map((c) => ({ id: c.id, name: c.name, removed: false })), { id: "old", name: "4Б", removed: true }],
  history_class: ({ classId }) => {
    const row = (id: string, name: string, removed = false) => ({ id, name, removed });
    const cell = (rowId: string, workId: string, patch: Partial<any> = {}) => ({
      rowId, workId, participantId: `p-${rowId}`, grade: 4, score: 2, percent: 75, status: "submitted", pendingReview: false, lateAnswers: 0, variant: null, ...patch,
    });
    return {
      className: classId ? classes.find((c) => c.id === classId)?.name ?? "5А" : null,
      rows: [row("s1", "Иванов Иван"), row("s2", "Петрова Анна"), row("s3", "Сидоров Олег", true)],
      columns: work ? [{ workId: work.id, startedAt: work.startedAt, title: work.title, subject: work.doc.subject.trim() }] : [],
      cells: work
        ? [cell("s1", work.id, { grade: 5, score: 3, percent: 100 }), cell("s2", work.id, { grade: 2, score: 1, percent: 33 }), cell("s3", work.id, { grade: null, score: null, percent: null, status: "in_progress" })]
        : [],
    };
  },
  history_work: () => ({
    work,
    subject: work.doc.subject.trim(),
    lesson,
    questionPoints: work.doc.questions.map((q: any) => q.points),
    rows: [
      { participantId: participants[0]?.id ?? "p1", name: "Иванов Иван", status: "submitted", answered: 2, score: 3, percent: 100, grade: 5, perQuestion: [1, 2], perQuestionMax: [1, 2], perQuestionPending: [false, false], variant: null },
      { participantId: "p2", name: "Петрова Анна", status: "closed", answered: 1, score: 1, percent: 33.3, grade: 2, perQuestion: [1, 0], perQuestionPending: [false, true], pendingReview: true, lateAnswers: 1, variant: null, perQuestionMax: [1, 2] },
      { participantId: "p3", name: "Сидоров Олег", status: "in_progress", answered: 1, score: null, percent: null, grade: null, perQuestion: [0, 0], perQuestionPending: [false, false], perQuestionMax: [1, 2], variant: null },
    ],
    absent: ["Абрамов Пётр"],
  }),
  history_export_xlsx: () => undefined,
  history_export_class_xlsx: () => undefined,
  history_delete_work: () => undefined,
  history_delete_lesson: () => undefined,
  history_clear: () => 0,
  take_opened_files: () => [],
  "plugin:dialog|save": ({ options }) => options?.defaultPath ?? "/tmp/test.test",
  "plugin:dialog|open": () => recent[0]?.path ?? null,
  "plugin:event|listen": () => ++callbackId,
  "plugin:event|unlisten": () => undefined,
  "plugin:window|set_theme": () => undefined,
  "plugin:window|set_title": ({ value }) => {
    document.title = value;
  },
};

(window as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => undefined };
(window as any).__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
  transformCallback: () => ++callbackId,
  invoke: async (cmd: string, args: any) => {
    const h = handlers[cmd];
    if (!h) {
      console.warn("[devMock] нет обработчика", cmd, args);
      return null;
    }
    return h(args);
  },
};
