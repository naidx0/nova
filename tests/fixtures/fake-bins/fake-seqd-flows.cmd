@echo off
rem Windows shim: the fake is a POSIX shell script, run it with Git for Windows' sh (and its sleep).
set "GITBIN=%ProgramFiles%\Git\usr\bin"
if exist "%GITBIN%\sh.exe" set "PATH=%GITBIN%;%PATH%"
sh "%~dp0fake-seqd-flows" %*
