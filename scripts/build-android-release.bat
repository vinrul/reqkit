@echo off
setlocal EnableExtensions DisableDelayedExpansion
title ReqKit - Build Android Release

for %%I in ("%~dp0..") do set "REPO=%%~fI"
set "ANDROID=%REPO%\platforms\android"
set "OUTPUT=%REPO%\release"
set "RC=1"

set "KEY_CONFIG=%REPO%\keystore.properties"
if not exist "%KEY_CONFIG%" (
    for %%I in ("%REPO%\..") do set "KEY_CONFIG=%%~fI\keystore.properties"
)
if not exist "%KEY_CONFIG%" (
    echo ERROR: keystore.properties tidak ditemukan di root repo atau folder induknya.
    goto :finish
)
if not exist "%ANDROID%\gradlew.bat" (
    echo ERROR: Folder platforms\android tidak ditemukan.
    goto :finish
)

if not defined ANDROID_HOME set "ANDROID_HOME=%ANDROID_SDK_ROOT%"
if not defined ANDROID_HOME set "ANDROID_HOME=%LOCALAPPDATA%\Android\Sdk"
if not defined ANDROID_NDK_HOME set "ANDROID_NDK_HOME=%ANDROID_HOME%\ndk\27.0.12077973"
if not exist "%ANDROID_NDK_HOME%\source.properties" (
    echo ERROR: Atur ANDROID_NDK_HOME ke folder NDK Android.
    goto :finish
)
set "SIGNER=%ANDROID_HOME%\build-tools\36.0.0\apksigner.bat"
if not exist "%SIGNER%" (
    echo ERROR: Android SDK Build-Tools 36.0.0 belum tersedia.
    goto :finish
)

pushd "%REPO%" || goto :finish

echo [1/3] Kompilasi Rust (reqkit-app) untuk ARM64 dan x86_64...
set "CMAKE_GENERATOR=Ninja"
set "CMAKE_TOOLCHAIN_FILE=%ANDROID_NDK_HOME%\build\cmake\android.toolchain.cmake"
set "ANDROID_NDK=%ANDROID_NDK_HOME%"
set "ANDROID_PLATFORM=android-26"
cargo ndk -P 26 -t arm64-v8a -t x86_64 -o platforms/android/src/main/jniLibs build -p reqkit-app --release --locked
if errorlevel 1 goto :done
if not exist "platforms\android\src\main\jniLibs\arm64-v8a\libreqkit.so" goto :done
if not exist "platforms\android\src\main\jniLibs\x86_64\libreqkit.so" goto :done

echo [2/3] Membuat dan menandatangani APK release...
call "%ANDROID%\gradlew.bat" -p "%ANDROID%" --console=plain --no-configuration-cache "-PreqkitSigningFile=%KEY_CONFIG%" assembleRelease
if errorlevel 1 goto :done

echo [3/3] Memeriksa tanda tangan dan menyalin APK...
powershell.exe -NoLogo -NoProfile -NonInteractive -Command ^
  "$ErrorActionPreference='Stop'; $dir=Join-Path $env:ANDROID 'build\outputs\apk\release';" ^
  "$meta=Get-Content -LiteralPath (Join-Path $dir 'output-metadata.json') -Raw | ConvertFrom-Json;" ^
  "if($meta.variantName -ne 'release' -or $meta.elements.Count -ne 1){throw 'Metadata APK release tidak sesuai.'};" ^
  "$item=$meta.elements[0]; $apk=Join-Path $dir $item.outputFile;" ^
  "if($item.outputFile -match 'unsigned'){throw 'APK belum ditandatangani.'};" ^
  "& $env:SIGNER verify --verbose $apk; if($LASTEXITCODE -ne 0){throw 'Tanda tangan APK tidak valid.'};" ^
  "$null=[IO.Directory]::CreateDirectory($env:OUTPUT); $dest=Join-Path $env:OUTPUT ('ReqKit-'+$item.versionName+'-release.apk');" ^
  "function Read-ApkDigest($path){$sha=[Security.Cryptography.SHA256]::Create();$stream=[IO.File]::OpenRead($path);try{return [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','')}finally{$stream.Dispose();$sha.Dispose()}};" ^
  "Copy-Item -LiteralPath $apk -Destination $dest -Force; $hash=Read-ApkDigest $dest;" ^
  "if($hash -ne (Read-ApkDigest $apk)){throw 'Salinan APK tidak cocok.'};" ^
  "Write-Host ('APK: '+$dest); Write-Host ('SHA256: '+$hash)"
if errorlevel 1 goto :done
set "RC=0"

:done
popd
:finish
if "%RC%"=="0" (
    echo BERHASIL: APK release siap digunakan.
) else (
    echo GAGAL: Periksa pesan di atas.
)
if /i not "%~1"=="--no-pause" pause
exit /b %RC%
