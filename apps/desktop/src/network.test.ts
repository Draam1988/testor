import { describe, expect, it } from "vitest";
import { parseSaved, pickAddress } from "./network";

const at = (ip: string, label: string) => ({ ip, iface: label, label, url: `http://${ip}:8765` });
const wifi = at("192.168.1.5", "Wi‑Fi");
const cable = at("10.0.0.7", "Кабель");

describe("выбор сети для QR", () => {
  it("без выбора — первая", () => {
    expect(pickAddress([wifi, cable], null)).toBe(wifi);
    expect(pickAddress([], null)).toBeNull();
  });

  it("выбранная сеть остаётся, даже когда адрес в ней сменился", () => {
    expect(pickAddress([wifi, cable], { ip: "10.0.0.7", iface: "Кабель" })).toBe(cable);
    expect(pickAddress([wifi, cable], { ip: "10.0.0.99", iface: "Кабель" })).toBe(cable);
  });

  it("сети нет или на одной карте два адреса — первая", () => {
    expect(pickAddress([wifi], { ip: "10.0.0.7", iface: "Кабель" })).toBe(wifi);
    expect(pickAddress([wifi, cable, at("10.0.0.8", "Кабель")], { ip: "10.0.0.99", iface: "Кабель" })).toBe(wifi);
  });

  it("испорченная запись не мешает", () => {
    for (const raw of [null, "", "{", "5", "{}", '{"ip":1,"iface":"x"}']) expect(parseSaved(raw)).toBeNull();
    expect(parseSaved('{"ip":"1.2.3.4","iface":"x"}')).toEqual({ ip: "1.2.3.4", iface: "x" });
  });
});
