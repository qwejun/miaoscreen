@echo off
rem The execution policy on this machine is Restricted, so a plain .ps1 cannot
rem be run by double-click or from cmd. This wrapper is the entry point:
rem
rem   build.cmd                       debug build of the app
rem   build.cmd --timings             same, plus target/cargo-timings/
rem   build.cmd -p bongocat-kurocat   only one crate
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0build.ps1" %*
