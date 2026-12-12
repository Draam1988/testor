import { save } from "@tauri-apps/plugin-dialog";
import { testsDir } from "./api";

export async function chooseResultsPath(name: string) {
  const filename = name.replace(/[\\/:*?"<>|]/g, "_").replace(/\s+/g, " ").trim();
  const path = await save({
    title: "Сохранить результаты",
    defaultPath: `${await testsDir()}/${filename}.xlsx`,
    filters: [{ name: "Таблица Excel", extensions: ["xlsx"] }],
  });
  if (!path) return null;
  return path.toLowerCase().endsWith(".xlsx") ? path : `${path}.xlsx`;
}
