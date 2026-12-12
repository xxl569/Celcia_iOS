@echo off
chcp 65001 >nul
setlocal

set "ROOT=%~dp0"
set "GODOT=U:\anti\yz\tools\godot\Godot_v4.3-stable_win64_console.exe"
set "LDID=U:\anti\yz\tools\ldid.exe"
set "SHELL_ZIP=%ROOT%build\ios\Celcia_iOS_Shell.zip"
set "PCK_OUT=%ROOT%build\ios\Celcia_iOS.pck"
set "IPA_OUT=%ROOT%build\ios\Celcia_iOS_TrollStore.ipa"
set "REPORT_OUT=%ROOT%reports\ipa_report.json"

if not exist "%SHELL_ZIP%" (
    echo [ERROR] 未找到云端编译母包: %SHELL_ZIP%
    echo 请先拉取 GitHub Actions 产物 Celcia_iOS_Shell.zip 放入 build\ios\
    pause
    exit /b 1
)

echo [1/3] 导出最新 iOS PCK...
python "%ROOT%tools\package_trollstore_ipa.py" export-pck --godot "%GODOT%" --project "%ROOT%project" --output "%PCK_OUT%"
if %ERRORLEVEL% neq 0 (
    echo [ERROR] PCK 导出失败!
    pause
    exit /b 1
)

echo [2/3] 3 秒热组装 TrollStore IPA（同步更新母包 PCK）...
python "%ROOT%tools\package_trollstore_ipa.py" package --app-shell "%SHELL_ZIP%" --pck "%PCK_OUT%" --out-shell "%SHELL_ZIP%" --output "%IPA_OUT%"
if %ERRORLEVEL% neq 0 (
    echo [ERROR] IPA 组装失败!
    pause
    exit /b 1
)

echo [3/3] 执行 ldid -e 三权限与合规硬检...
python "%ROOT%tools\package_trollstore_ipa.py" verify-ipa --ipa "%IPA_OUT%" --ldid "%LDID%" --report "%REPORT_OUT%"
if %ERRORLEVEL% neq 0 (
    echo [ERROR] IPA 硬检失败!
    pause
    exit /b 1
)

echo.
echo [SUCCESS] 本地 3 秒热打包完成:
echo   IPA: %IPA_OUT%
echo   报告: %REPORT_OUT%
pause
exit /b 0
