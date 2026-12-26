@echo off
call "%~dp0..\packaging\android\package-android.bat" %*
exit /b %errorlevel%
