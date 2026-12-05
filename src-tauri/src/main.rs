// GUI 程式不要主控台視窗（連 dev 建置也不要有，除錯訊息走 `logln!` 寫檔案）
#![windows_subsystem = "windows"]

fn main() {
    pi_desktop_lib::run()
}
