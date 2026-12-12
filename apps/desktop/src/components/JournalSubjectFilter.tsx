export const subjectLabel = (subject: string) => subject || "Предмет не указан";

// Пустое значение фильтра означает «Все предметы».
export const subjectKey = (subject: string) => `subject:${subject.trim().toLowerCase().replace(/ё/g, "е")}`;

export function JournalSubjectFilter({
  works,
  value,
  onChange,
}: {
  works: readonly { subject: string }[];
  value: string;
  onChange: (value: string) => void;
}) {
  const options = new Map<string, string>();
  for (const { subject } of works) {
    const key = subjectKey(subject);
    if (!options.has(key)) options.set(key, subjectLabel(subject));
  }
  const sorted = [...options].sort((a, b) => a[1].localeCompare(b[1], "ru"));

  return (
    <select aria-label="Предмет" className={value ? "select on" : "select"} value={value} onChange={(e) => onChange(e.target.value)}>
      <option value="">Все предметы</option>
      {sorted.map(([key, label]) => <option key={key} value={key}>{label}</option>)}
    </select>
  );
}
