@echo off
chcp 65001 >nul
setlocal
set "GODOT_EXE=U:\anti\yz\tools\godot\Godot_v4.3-stable_win64_console.exe"
set "PROJ_DIR=U:\anti\yz\projects\celcia_ios\project"
set "LOG_DIR=U:\anti\yz\scratchpad\261212"
if not exist "%LOG_DIR%" mkdir "%LOG_DIR%"
if not exist "%GODOT_EXE%" (
    echo [ERROR] 未找到 Godot 4.3 可执行文件: %GODOT_EXE%
    pause
    exit /b 1
)
set "ASSETS_DIR=U:/anti/yz/raw_games/10"
echo 正在启动《圣骑士塞尔西娅 ～恶毒的公主～》Windows 1:1 试玩窗口...
echo 当前外置资产目录：%ASSETS_DIR%
echo 提示：支持拖入或命令行附加 --script=10 --block=0 参数直跳指定章节。
"%GODOT_EXE%" --path "%PROJ_DIR%" -- --assets=%ASSETS_DIR% %* > "%LOG_DIR%\celcia_pc_play.log" 2>&1
if errorlevel 1 (
    echo [ERROR] 游戏异常退出，请查看日志：%LOG_DIR%\celcia_pc_play.log
    pause
    exit /b 1
)
endlocal
