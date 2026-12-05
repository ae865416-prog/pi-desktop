@echo off
rem ---------------------------------------------------------------------------
rem 一鍵開發模式：vite 沒在跑就背景起一個（隱藏視窗、log 丟 tmp\dev.log），
rem 然後開 debug 版 pi-desktop.exe，最後這個 cmd 視窗自己收掉。
rem 用法：在檔案總管雙擊，或 bash 裡 cmd //c scripts\dev-open.cmd
rem 注意：這支檔案存成 cp950(Big5)，cmd 才讀得懂中文，別用編輯器轉成 UTF-8。
rem ---------------------------------------------------------------------------
setlocal enabledelayedexpansion
cd /d "%~dp0.."
set "ROOT=%CD%"
set "URL=http://localhost:1420/"
set "EXE=%ROOT%\src-tauri\target\debug\pi-desktop.exe"
set "SLEEP=ping -n 2 127.0.0.1"

if not exist "%EXE%" (
  echo [dev-open] 找不到 %EXE%
  echo [dev-open] 先編譯一次: npm run tauri build
  pause
  exit /b 1
)
if not exist "%ROOT%\tmp" mkdir "%ROOT%\tmp"

rem 1420 已經有人在服務就別重開（curl 連得到就當活著）
curl -s --max-time 2 -o NUL "%URL%" >nul 2>&1 && goto launch

echo [dev-open] vite 沒在跑 背景啟動中...
powershell -NoProfile -WindowStyle Hidden -Command ^
  "Start-Process -WindowStyle Hidden -FilePath 'npm.cmd' -ArgumentList 'run','dev' -WorkingDirectory '%ROOT%' -RedirectStandardOutput '%ROOT%\tmp\dev.log' -RedirectStandardError '%ROOT%\tmp\dev.err.log'"

set /a tries=0
:wait
set /a tries+=1
%SLEEP% >nul 2>&1
curl -s --max-time 2 -o NUL "%URL%" >nul 2>&1 && goto ready
if !tries! lss 30 goto wait
echo [dev-open] vite 30 秒內起不來，看 tmp\dev.log
pause
exit /b 1

:ready
echo [dev-open] vite 好了

:launch
start "" "%EXE%"
rem 這個 cmd 視窗自己關掉（vite 是獨立隱藏進程，不會跟著死）
exit
