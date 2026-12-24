import { expect, it } from "vitest";
import type { Episode, Watch } from "@testor/shared";
import { duration, feed, internetText, notes, summary } from "./watchText";

const empty: Watch = {
  leaves: 0, hiddenMs: 0, longestMs: 0, approximate: false, short: 0, gaps: 0, offlineMs: 0, networkMs: 0, full: false,
  hiddenSince: null, offlineSince: null, internet: [], episodes: [], blurs: [], resets: [],
};
const leave: Episode = { startedAt: 1000, endedAt: 15_000, hiddenMs: 14_000, hiddenMaxMs: null, offlineMs: null, internet: false, clockWrong: false, question: 5 };
const texts = (w: Partial<Watch>) => feed({ ...empty, ...w }).map((l) => [l.text, l.tone]);
const rows = (w: Partial<Watch>, offline = false) => summary({ ...empty, ...w }, offline, 100_000).map((l) => l.text);

it("таблица замысла — словами", () => {
  expect(texts({ episodes: [leave] })).toEqual([["Уход со страницы · 14 с · вопрос 5", "plain"]]);
  expect(texts({ episodes: [{ ...leave, internet: true }] })).toEqual([["Уход со страницы · 14 с · вопрос 5 · на телефоне есть интернет", "bad"]]);
  expect(texts({ internet: [{ startedAt: 1, ms: 0, question: null }] })).toEqual([["На телефоне есть интернет", "bad"]]);
  expect(texts({ episodes: [{ ...leave, hiddenMs: null, offlineMs: 40_000, question: null }] })).toEqual([["Не было связи · 40 с", "muted"]]);
  expect(texts({ blurs: [{ startedAt: 1, ms: 3000, question: 2 }] })).toEqual([["Возможно, окно поверх страницы · 3 с · вопрос 2", "muted"]]);
  expect(texts({ resets: [{ at: 1000, back: 121_000 }, { at: 200_000, back: null }] }).map(([t]) => t)).toEqual([
    "Подпись сброшена · новый вход через 2 мин",
    "Подпись сброшена · нового входа не было",
  ]);
  expect(texts({ episodes: [{ ...leave, hiddenMs: 22_000, hiddenMaxMs: 317_000, offlineMs: 300_000, clockWrong: true }] })[0][0]).toBe(
    "Уход со страницы · от 22 с до 5 мин 17 с · вопрос 5 · не было связи 5 мин · время телефона недостоверно",
  );
});

it("десять уходов по секунде отличимы от одного на десять", () => {
  expect(rows({ leaves: 10, hiddenMs: 10_000, longestMs: 1000 })).toEqual(["10 уходов · 10 с · самый долгий 1 с"]);
  expect(rows({ leaves: 1, hiddenMs: 10_000, longestMs: 10_000 })).toEqual(["1 уход · 10 с"]);
});

it("сейчас: скрыта, не на связи, и ничего лишнего", () => {
  expect(rows({})).toEqual([]);
  expect(rows({ hiddenSince: 86_000 })).toEqual(["Страница скрыта 14 с"]);
  expect(rows({ hiddenSince: 86_000, offlineSince: 60_000 }, true)).toEqual(["Не на связи 40 с · перед этим страница была скрыта"]);
  expect(rows({}, true)).toEqual(["Не на связи"]);
});

it("неполнота и проверка интернета названы прямо", () => {
  expect(notes({ ...empty, full: true, networkMs: 60_000 })).toHaveLength(2);
  expect(internetText({ confirmed: false, found: 0, of: 20 }).text).toContain("не подтверждена");
  expect(internetText({ confirmed: true, found: 3, of: 20 })).toMatchObject({ text: "Интернет замечен у 3 из 20", tone: "bad" });
  expect([duration(400), duration(120_000)]).toEqual(["меньше 1 с", "2 мин"]);
});
