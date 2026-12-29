@echo off
setlocal
cd /d "%~dp0"
"%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /reference:System.Windows.Forms.dll /out:StretchPilot.exe Launcher.cs
if errorlevel 1 exit /b 1
echo Built StretchPilot.exe
