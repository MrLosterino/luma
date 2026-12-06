@echo off
rem Neue LUMA-Version auf GitHub veroeffentlichen (Repository MrLosterino/luma):
rem baut LUMA.exe und LUMA-Setup.exe, laedt den Code hoch und legt ein Release
rem "v<Version>" mit beiden Dateien an. Jedes installierte LUMA ab 3.2.3 findet es
rem beim naechsten Start und zeigt "Update verfuegbar".
rem Vorher in Cargo.toml die Versionsnummer erhoehen (z. B. 3.2.3 -> 3.2.4).
rem Braucht Rust, Git und die GitHub CLI (einmal: gh auth login).
setlocal
cd /d "%~dp0"
set "VER="
for /f "tokens=3" %%v in ('findstr /b /c:"version = " Cargo.toml') do if not defined VER set "VER=%%~v"
if not defined VER (echo Versionsnummer in Cargo.toml nicht gefunden. & exit /b 1)
gh release view v%VER% >nul 2>&1 && (echo Version %VER% ist schon auf GitHub - zuerst in Cargo.toml die Version erhoehen. & exit /b 1)
call "%~dp0exe-bauen.cmd" || exit /b 1
git add -A
git commit -q -m "LUMA %VER%"
git push -q origin main || exit /b 1
gh release create v%VER% dist\LUMA.exe dist\LUMA-Setup.exe dist\So-funktionieren-Updates.txt --title "LUMA %VER%" --notes "LUMA %VER%. Installieren: LUMA-Setup.exe starten. Wer LUMA ab 3.2.3 hat, bekommt das Update automatisch angeboten (Update verfuegbar -> Jetzt aktualisieren -> Neu starten)." || exit /b 1
echo.
echo Fertig: LUMA %VER% ist auf GitHub veroeffentlicht.
