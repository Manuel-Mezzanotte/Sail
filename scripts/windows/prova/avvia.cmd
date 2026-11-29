@echo off
rem Sail's trial run in the virtual machine, started on the desktop by the
rem task SailProva (scripts/windows/vm.sh try): its own data, the log in
rem C:\src\prova\sail.log.
set SAIL_DATA_DIR=C:\src\prova\dati
set SAIL_DEBUG=1
set RUST_BACKTRACE=1
set /p ADDRESS=<C:\src\prova\indirizzo.txt
C:\src\Sail\target\debug\sail.exe %ADDRESS% > C:\src\prova\sail.log 2>&1
