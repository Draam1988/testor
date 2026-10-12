// Разбор списка учеников, вставленного из Word, Excel или электронного журнала.

/** Строки-заголовки таблиц, которые не являются учениками. */
const HEADER = /^(№|n|no|п\/п|фио|ф\.и\.о\.?|фамилия|имя|отчество|ученик|учащийся|обучающийся)$/i;

/**
 * Каждая непустая строка — ученик. Из строки убираются нумерация («1.», «1)»),
 * колонки-номера из таблиц и строки-заголовки («№», «ФИО», «Фамилия Имя»).
 */
export function parseRoster(text: string): string[] {
  const names: string[] = [];
  for (const line of text.replace(/\r\n?/g, "\n").split("\n")) {
    // Колонки из Excel (табуляция) или CSV (точка с запятой).
    const cells = line
      .split(/[\t;]/)
      .map((c) => c.trim())
      .filter((c) => c && !/^\d+[.)]?$/.test(c));
    const name = cells
      .join(" ")
      .replace(/^\d+\s*[.)]\s*/, "")
      .replace(/\s+/g, " ")
      .trim();
    if (!name) continue;
    if (name.split(" ").every((w) => HEADER.test(w.replace(/[,:]$/, "")))) continue;
    names.push(name);
  }
  return names;
}
