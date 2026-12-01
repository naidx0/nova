@echo off
rem Fake `npm install -g <pkg>@<version>` for the Windows seq-clis tests (twin of ./npm).
rem Layout: %FAKE_PREFIX%\node_modules\<pkg>\VERSION (the Windows npm global layout).
rem A version equal to %FAKE_BROKEN% "installs" but then reports garbage. FAKE_EACCES fails like npm.
rem Every call is appended to %FAKE_PREFIX%\npm.log.
>>"%FAKE_PREFIX%\npm.log" echo npm %*
if "%~1"=="uninstall" goto uninstall
if not "%~1"=="install" (echo fake npm: unsupported %* 1>&2 & exit /b 2)
if not "%~2"=="-g" (echo fake npm: unsupported %* 1>&2 & exit /b 2)
set "spec=%~3"
set "pkg="
set "ver="
for /f "tokens=1,2 delims=@" %%a in ("%spec%") do (set "pkg=%%a" & set "ver=%%b")
if "%spec:~0,1%"=="@" set "pkg=@%pkg%"
set "dir=%FAKE_PREFIX%\node_modules\%pkg:/=\%"
if defined FAKE_EACCES (
  echo npm ERR! code EACCES 1>&2
  echo npm ERR! syscall mkdir 1>&2
  echo npm ERR! The operation was rejected by your operating system. 1>&2
  exit /b 243
)
if not exist "%dir%\" (echo no such package %pkg% 1>&2 & exit /b 1)
if "%ver%"=="%FAKE_BROKEN%" (>"%dir%\VERSION" echo garbage) else (>"%dir%\VERSION" echo %ver% ^(Claude Code^))
echo added 1 package
exit /b 0

:uninstall
if not "%~2"=="-g" (echo fake npm: unsupported %* 1>&2 & exit /b 2)
if defined FAKE_EACCES (
  echo npm ERR! code EPERM 1>&2
  echo npm ERR! The operation was rejected by your operating system. 1>&2
  exit /b 243
)
set "pkg=%~3"
set "dir=%FAKE_PREFIX%\node_modules\%pkg:/=\%"
if exist "%dir%\" rmdir /s /q "%dir%"
for %%e in (cmd ps1) do if exist "%FAKE_PREFIX%\claude.%%e" del /q "%FAKE_PREFIX%\claude.%%e"
if exist "%FAKE_PREFIX%\claude" del /q "%FAKE_PREFIX%\claude"
echo removed 1 package
