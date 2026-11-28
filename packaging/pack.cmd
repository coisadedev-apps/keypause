@echo off
rem ponytail: caminho do SDK fixo na versao 10.0.26100.0; ajustar se instalar outra versao.
"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\makeappx.exe" pack /o /d "%USERPROFILE%\Downloads\keypause-layout" /p "%USERPROFILE%\Downloads\KeyPause.msix"
pause
