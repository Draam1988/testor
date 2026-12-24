// Запросы к программе учителя.
import {
  CODE_HEADER,
  TOKEN_HEADER,
  type Answer,
  type AttemptReport,
  type JoinRequest,
  type JoinResponse,
  type StudentState,
  type WorkPayload,
} from "@testor/shared";

export class ApiError extends Error {
  constructor(message: string, public status = 0, public code?: string) { super(message); }
  /** Приём закончился или подпись сброшена: надо перечитать состояние. Решаем по коду, не по фразе. */
  get closed() { return this.code === "closed" || this.status === 401; }
  get retryable() { return this.status === 0 || this.status >= 500 || this.status === 429; }
}

async function request<T>(path: string, init: RequestInit = {}, token?: string | null, code?: string | null): Promise<T> {
  const headers: Record<string, string> = { "content-type": "application/json" };
  if (token) headers[TOKEN_HEADER] = token;
  if (code) headers[CODE_HEADER] = code;
  let res: Response;
  let body: any;
  const controller = new AbortController();
  const abort = () => controller.abort();
  if (init.signal?.aborted) abort();
  init.signal?.addEventListener("abort", abort, { once: true });
  const timeout = setTimeout(abort, 15_000);
  try {
    res = await fetch(path, { ...init, signal: controller.signal, headers, cache: "no-store" });
    // Тело читается под тем же сроком: сеть может оборваться и посреди ответа.
    const text = await res.text();
    try {
      body = JSON.parse(text);
    } catch (e) {
      if (res.ok) throw e;
      body = null;
    }
  } catch {
    throw new ApiError("Нет связи с компьютером учителя");
  } finally {
    clearTimeout(timeout);
    init.signal?.removeEventListener("abort", abort);
  }
  if (!res.ok) throw new ApiError(body?.error ?? `Ошибка ${res.status}`, res.status, body?.code);
  return body as T;
}

export const getState = (token: string | null, code: string | null) => request<StudentState>("/api/state", {}, token, code);
export const join = (req: JoinRequest) =>
  request<JoinResponse>("/api/join", { method: "POST", body: JSON.stringify(req) });
export const leave = (token: string) => request<null>("/api/leave", { method: "POST" }, token);
export const ready = (token: string) => request<null>("/api/ready", { method: "POST" }, token);
export const wakeShown = (token: string, number: number) =>
  request<null>("/api/wake-shown", { method: "POST", body: JSON.stringify({ number }) }, token);
export const ping = () => request<unknown>("/api/ping");

// Работа
export const workOpen = (token: string, signal?: AbortSignal) => request<WorkPayload>("/api/work/open", { method: "POST", body: "{}", signal }, token);
export const workAnswer = (token: string, questionId: string, answer: Answer, workId: string, signal?: AbortSignal) =>
  request<null>("/api/work/answer", { method: "POST", body: JSON.stringify({ questionId, answer, workId }), signal }, token);
export const workSubmit = (token: string, workId: string) => request<null>("/api/work/submit", { method: "POST", body: JSON.stringify({ workId }) }, token);
/** Ответы, не успевшие уйти до конца работы. open — попытка ещё открыта, слать обычным путём. */
export const workLate = (token: string, workId: string, answers: Record<string, Answer>) =>
  request<{ open: boolean; notCounted: number }>("/api/work/late", { method: "POST", body: JSON.stringify({ workId, answers }) }, token);
export const assetUrl = (workId: string, assetId: string) => `/api/work/${workId}/asset/${assetId}`;
export const workResult = (token: string) => request<AttemptReport>("/api/work/result", {}, token);
