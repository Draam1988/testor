import { codeFromAddress } from "@testor/shared";
import { expect, it } from "vitest";

it("код из адреса: 3–10 латинских букв и цифр", () => {
  for (const code of ["302", "K7QX2", "KABINET30", "KABINET302"]) {
    expect(codeFromAddress(`/${code}`, "")).toBe(code);
    expect(codeFromAddress(`/${code}/`, "")).toBe(code);
    expect(codeFromAddress("/", `?k=${code}`)).toBe(code);
  }
  for (const path of ["/", "/12", "/KABINET3021", "/каб302", "/a/b"]) expect(codeFromAddress(path, "")).toBeNull();
  expect(codeFromAddress("/", "?k=12")).toBeNull();
});
