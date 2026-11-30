@echo off
rem The shipping build: release profile plus the `production` feature.
rem
rem   build.cmd          debug build, Development environment
rem   build-release.cmd  optimised build, Production environment (this file)
rem
rem The profile is not what makes a build shippable. `production` is: it turns on
rem login-at-startup, the remote plugin catalog and the production configuration
rem root. A plain `cargo build --release` produces a Development binary whose
rem startup switch can only answer "unavailable in development builds".
rem
rem Two things are deliberately not set:
rem
rem   CC                    MinGW's gcc makes aws-lc-sys and libdeflate-sys emit
rem                         MinGW objects, and the MSVC linker then reports a
rem                         screenful of unresolved symbols. Let `cc` find MSVC.
rem   BONGCAT_LIVE2D_STUB   vendor\cubism has the real Core. A build that links
rem                         the stand-in installs and then loads no Live2D model.
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
set "RUSTFLAGS="
set "BONGCAT_LIVE2D_STUB="

cd /d "%~dp0desktop"
if errorlevel 1 goto fail

echo.
echo Building release + production. First run takes 10-20 minutes.
echo Do not close this window.
echo.

cargo build --release -p bongocat-app --features production
if errorlevel 1 goto fail

echo.
echo BUILD OK
echo   %~dp0desktop\target\release\bongocat-app.exe
pause
exit /b 0

:fail
echo.
echo BUILD FAILED
pause
exit /b 1
