@echo off
rem A second start of the trial Sail, on the same trial data, with the
rem arguments in ancora.txt: the Sail already open should get them.
set SAIL_DATA_DIR=C:\src\prova\dati
set /p ARGOMENTI=<C:\src\prova\ancora.txt
C:\src\Sail\target\debug\sail.exe %ARGOMENTI% >> C:\src\prova\ancora.log 2>&1
