import { expect, it } from "vitest";
import { INTERNET_PROBE_URL } from "@testor/shared";
import { probeUrlOf } from "./probeSite";

it("сайт учителя превращается в адрес для телефонов", () => {
  expect(probeUrlOf("vk.ru")).toBe(INTERNET_PROBE_URL);
  expect(probeUrlOf("  https://VK.ru/ ")).toBe(INTERNET_PROBE_URL);
  expect(probeUrlOf("https://school.ru/ping?a=1#x")).toBe("https://school.ru/ping?a=1");
  expect(probeUrlOf("школа.рф")).toBe("https://xn--80atdl2c.xn--p1ai/favicon.ico");
});

it("негодный адрес не принимается", () => {
  for (const bad of ["", " ", "vk", "http://vk.ru", "ftp://vk.ru", "192.168.0.1", "https://[::1]/", "localhost", "router.local", "vk ru", "a@vk.ru", "https://"]) {
    expect(probeUrlOf(bad), bad).toBeNull();
  }
});
