@echo off
setlocal
cd /d "%~dp0"
"%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /optimize+ /target:library /reference:System.Management.dll /reference:System.Windows.Forms.dll /reference:System.Drawing.dll /out:DisplayBridge.dll DisplayBridge.cs
if errorlevel 1 exit /b 1
"%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /optimize+ /target:winexe /win32icon:Pilot.ico /reference:System.Windows.Forms.dll /resource:Dashboard.ps1,Dashboard.ps1 /resource:Engine.ps1,Engine.ps1 /resource:View.xaml,View.xaml /resource:Pilot.ico,Pilot.ico /resource:DisplayBridge.dll,DisplayBridge.dll /out:StretchPilot.exe Launcher.cs
if errorlevel 1 exit /b 1
echo Built StretchPilot.exe
