// Адрес встроенного сервера для окна учителя (картинки из копий тестов в работах).
import { useEffect, useState } from "react";
import { serverInfo } from "./api";

let portPromise: Promise<number> | null = null;

export function useAssetUrl(): ((workId: string, assetId: string) => string) | null {
  const [port, setPort] = useState<number | null>(null);
  useEffect(() => {
    portPromise ??= serverInfo().then((i) => i.port);
    portPromise.then(setPort).catch(() => {});
  }, []);
  return port === null ? null : (workId, assetId) => `http://127.0.0.1:${port}/api/work/${workId}/asset/${assetId}`;
}
