@echo off
rem Bien dich bang trinh bien dich co san trong Windows, khong can cai gi them.
cd /d "%~dp0"
set FW=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319
set MD=%WINDIR%\System32\WinMetadata
"%FW%\csc.exe" /nologo /unsafe /optimize+ /platform:x64 /codepage:65001 /target:winexe /win32manifest:app.manifest /win32icon:app.ico ^
 /lib:"%FW%\WPF" /r:PresentationCore.dll /r:PresentationFramework.dll /r:WindowsBase.dll /r:System.Xaml.dll /res:src\Glass.ps,Glass.ps ^
 /r:System.dll /r:System.Core.dll /r:Microsoft.CSharp.dll /r:System.Drawing.dll /r:System.Windows.Forms.dll /r:Microsoft.VisualBasic.dll ^
 /r:System.Runtime.dll /r:System.Runtime.WindowsRuntime.dll /r:System.Runtime.InteropServices.WindowsRuntime.dll ^
 /r:"%MD%\Windows.Media.winmd" /r:"%MD%\Windows.Foundation.winmd" /r:"%MD%\Windows.Storage.winmd" /r:"%MD%\Windows.Devices.winmd" ^
 /nowarn:649 /out:SuperWidgets.exe src\*.cs src\Find\*.cs
