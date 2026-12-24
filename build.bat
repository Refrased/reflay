@echo off
setlocal
cd /d "%~dp0"
echo Building REFLAY (release)...
cargo build --release
if errorlevel 1 (
    echo.
    echo BUILD FAILED. Scroll up for the first error.
    echo If cargo is not recognised, install Rust from https://rustup.rs
    echo and make sure the MSVC C++ Build Tools are installed.
    pause
    exit /b 1
)
echo.
echo Build OK.
echo Run:  %~dp0target\release\reflay.exe
echo.
pause
endlocal
