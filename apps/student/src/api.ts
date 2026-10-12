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

export class ApiError extends Error {}

async function request<T>(path: string, init: RequestInit = {}, token?: string | null, code?: string | null): Promise<T> {
  const headers: Record<string, string> = { "content-type": "application/json" };
  if (token) headers[TOKEN_HEADER] = token;
  if (code) headers[CODE_HEADER] = code;
  let res: Response;
  try {
    res = await fetch(path, { ...init, headers, cache: "no-store" });
  } catch {
    throw new ApiError("Нет связи с компьютером учителя");
  }
  const body = await res.json().catch(() => null);
  if (!res.ok) throw new ApiError(body?.error ?? `Ошибка ${res.status}`);
  return body as T;
}

export const getState = (token: string | null, code: string | null) => request<StudentState>("/api/state", {}, token, code);
export const join = (req: JoinRequest) =>
  request<JoinResponse>("/api/join", { method: "POST", body: JSON.stringify(req) });
export const leave = (token: string) => request<null>("/api/leave", { method: "POST" }, token);
export const ping = () => request<unknown>("/api/ping");

// Работа
export const workOpen = (token: string) => request<WorkPayload>("/api/work/open", { method: "POST", body: "{}" }, token);
export const workAnswer = (token: string, questionId: string, answer: Answer) =>
  request<null>("/api/work/answer", { method: "POST", body: JSON.stringify({ questionId, answer }) }, token);
export const workSubmit = (token: string) => request<null>("/api/work/submit", { method: "POST", body: "{}" }, token);
export const assetUrl = (workId: string, assetId: string) => `/api/work/${workId}/asset/${assetId}`;
export const workResult = (token: string) => request<AttemptReport>("/api/work/result", {}, token);
