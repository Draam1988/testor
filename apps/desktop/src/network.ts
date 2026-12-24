// Адрес компьютера для телефонов: один на всё окно, чтобы все QR вели в одну сеть.
import { useSyncExternalStore } from "react";
import type { NetAddress, ServerInfo } from "@testor/shared";
import { serverInfo } from "./api";

const KEY = "testor.network";
const POLL_MS = 3000;

/** Выбранная учителем сеть: адрес и сетевая карта — роутер мог выдать компьютеру другой адрес. */
export type SavedNetwork = Pick<NetAddress, "ip" | "iface">;

/** Та же сеть, что выбрана; нет её сейчас — первая из доступных. */
export function pickAddress(addresses: NetAddress[], saved: SavedNetwork | null): NetAddress | null {
  const byIp = addresses.find((a) => a.ip === saved?.ip);
  const byIface = addresses.filter((a) => a.iface === saved?.iface);
  return byIp ?? (byIface.length === 1 ? byIface[0] : addresses[0]) ?? null;
}

export function parseSaved(raw: string | null): SavedNetwork | null {
  try {
    const v = JSON.parse(raw ?? "null");
    return typeof v?.ip === "string" && typeof v?.iface === "string" ? { ip: v.ip, iface: v.iface } : null;
  } catch {
    return null;
  }
}

function load(): SavedNetwork | null {
  try {
    return parseSaved(localStorage.getItem(KEY));
  } catch {
    return null;
  }
}

interface State {
  info: ServerInfo | null;
  error: string | null;
  address: NetAddress | null;
}

let state: State = { info: null, error: null, address: null };
let saved: SavedNetwork | null | undefined;
const listeners = new Set<() => void>();
let timer: ReturnType<typeof setInterval> | null = null;

function update(info: ServerInfo | null, error: string | null) {
  if (saved === undefined) saved = load();
  state = { info, error, address: info && pickAddress(info.addresses, saved) };
  listeners.forEach((l) => l());
}

// Сеть компьютера может смениться, поэтому адреса перечитываются, пока их кто-то показывает.
const refresh = () =>
  serverInfo()
    .then((info) => update(info, null))
    .catch((e) => update(state.info, String(e)));

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (!timer) {
    refresh();
    timer = setInterval(refresh, POLL_MS);
  }
  return () => {
    listeners.delete(listener);
    if (!listeners.size && timer) {
      clearInterval(timer);
      timer = null;
    }
  };
}

export function selectNetwork(address: NetAddress) {
  saved = { ip: address.ip, iface: address.iface };
  try {
    localStorage.setItem(KEY, JSON.stringify(saved));
  } catch {
    /* выбор проживёт до закрытия программы */
  }
  update(state.info, state.error);
}

export const useNetwork = () => useSyncExternalStore(subscribe, () => state);
