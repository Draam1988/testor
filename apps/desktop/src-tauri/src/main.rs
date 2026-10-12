// В релизной сборке под Windows не открывать окно консоли.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    testor_lib::run()
}
