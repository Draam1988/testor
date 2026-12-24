import { expect, it } from "vitest";
import { addVariant, deleteVariant, duplicateVariant, newTest, pastedParts } from "./model";

it("новый вариант не получает занятое имя", () => {
  let doc = newTest();
  doc = addVariant(doc).doc;
  doc = addVariant(doc).doc;
  doc = deleteVariant(doc, doc.variants[1].id);
  doc = addVariant(doc).doc;
  doc = duplicateVariant(doc, null).doc;
  expect(doc.variants.map((v) => v.name)).toEqual(["Вариант 1", "Вариант 3", "Вариант 4", "Вариант 5"]);
});

it("вставленные формулы узнаются, цены остаются текстом", () => {
  expect(pastedParts("Найдите $x^2$ и $\\frac{1}{2}$.")).toEqual([
    { kind: "text", value: "Найдите " },
    { kind: "math", value: "x^2" },
    { kind: "text", value: " и " },
    { kind: "math", value: "\\frac{1}{2}" },
    { kind: "text", value: "." },
  ]);
  for (const plain of ["от $5 до $7", "$5, $7", "$5-$7", "\\$x$", "нет формул"]) expect(pastedParts(plain)).toEqual([{ kind: "text", value: plain }]);
  expect(pastedParts("$5 и $x$")).toEqual([
    { kind: "text", value: "$5 и " },
    { kind: "math", value: "x" },
  ]);
});
