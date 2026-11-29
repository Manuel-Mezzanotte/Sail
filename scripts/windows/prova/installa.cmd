@echo off
rem The install script tried on the virtual machine's desktop with the zip
rem of vm.sh release (copied to C:\src\prova), as the PC would run it.
set SAIL_ZIP=C:\src\prova\Sail-windows-x64.zip
powershell -NoProfile -ExecutionPolicy Bypass -File C:\src\Sail\scripts\windows\install.ps1 > C:\src\prova\installa.log 2>&1
