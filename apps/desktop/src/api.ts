// Обёртки над командами Tauri (Rust-часть).
import { invoke } from "@tauri-apps/api/core";
import type {
  AddStudentsResult,
  RecentTest,
  SchoolClass,
  ServerInfo,
  Student,
  TestDoc,
} from "@testor/shared";

export const serverInfo = () => invoke<ServerInfo>("server_info");
export const qrSvg = (text: string) => invoke<string>("qr_svg", { text });

// Тесты
export const testOpen = (path: string) => invoke<TestDoc>("test_open", { path });
export const testSave = (path: string, doc: TestDoc) => invoke<TestDoc>("test_save", { path, doc });
export const recentList = () => invoke<RecentTest[]>("recent_list");
export const recentRemove = (path: string) => invoke<void>("recent_remove", { path });
export const testsDir = () => invoke<string>("tests_dir");

// Журнал: классы и ученики
export const classesList = () => invoke<SchoolClass[]>("classes_list");
export const classCreate = (name: string) => invoke<SchoolClass>("class_create", { name });
export const classRename = (id: string, name: string) => invoke<void>("class_rename", { id, name });
export const classDelete = (id: string) => invoke<void>("class_delete", { id });
export const studentsList = (classId: string) => invoke<Student[]>("students_list", { classId });
export const studentsAdd = (classId: string, names: string[]) =>
  invoke<AddStudentsResult>("students_add", { classId, names });
export const studentRename = (id: string, name: string) => invoke<void>("student_rename", { id, name });
export const studentDelete = (id: string) => invoke<void>("student_delete", { id });
