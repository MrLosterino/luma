@echo off
rem Baut LUMA.exe und den Installer LUMA-Setup.exe neu und legt beide in den Ordner dist.
cd /d "%~dp0"
rem Laeuft LUMA gerade (z. B. der Hintergrund-Helfer), die alte Datei zur Seite legen
if exist target\release\luma.exe move /y target\release\luma.exe target\release\luma.old-%RANDOM%.exe >nul 2>&1
rem Den Namen des Windows-Kontos nicht in die fertigen Dateien schreiben
set "CARGO_ENCODED_RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=~"
cargo build --release || exit /b 1
cargo build --release --manifest-path installer\Cargo.toml --target-dir target || exit /b 1
if not exist dist mkdir dist
copy /y target\release\luma.exe dist\LUMA.exe >nul
copy /y target\release\luma-setup.exe dist\LUMA-Setup.exe >nul
echo Fertig: %~dp0dist\LUMA-Setup.exe (Installer) und %~dp0dist\LUMA.exe (ohne Installation)
