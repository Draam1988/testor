import { expect, it } from "vitest";
import { INTERNET_PROBE_URL } from "@testor/shared";
import { probeAddress, probeDelay } from "../../student/src/useInternetProbe";

it("каждый запрос — по новому адресу и в своё время", () => {
  expect(probeAddress("https://a.test/x")).toMatch(/^https:\/\/a\.test\/x\?n=\w+$/);
  expect(probeAddress("https://a.test/x?b=1")).toMatch(/^https:\/\/a\.test\/x\?b=1&n=\w+$/);
  expect(probeAddress("https://a.test")).not.toBe(probeAddress("https://a.test"));
  expect([probeDelay(0), probeDelay(1)]).toEqual([12_000, 18_000]);
});

it("адрес проверки — не задан или HTTPS", () => {
  expect(INTERNET_PROBE_URL ?? "https://").toMatch(/^https:\/\//);
});
