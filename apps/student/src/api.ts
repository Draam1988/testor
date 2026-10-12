// Запросы к программе учителя.
import { TOKEN_HEADER, type JoinRequest, type JoinResponse, type StudentState } from "@testor/shared";

export class ApiError extends Error {}

async function request<T>(path: string, init: RequestInit = {}, token?: string | null): Promise<T> {
  const headers: Record<string, string> = { "content-type": "application/json" };
  if (token) headers[TOKEN_HEADER] = token;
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

export const getState = (token: string | null) => request<StudentState>("/api/state", {}, token);
export const join = (req: JoinRequest) =>
  request<JoinResponse>("/api/join", { method: "POST", body: JSON.stringify(req) });
export const leave = (token: string) => request<null>("/api/leave", { method: "POST" }, token);
export const ping = () => request<unknown>("/api/ping");
