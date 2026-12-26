@echo off
setlocal EnableExtensions DisableDelayedExpansion
title ReqKit - Packaging Android Tablet

for %%I in ("%~dp0..\..") do set "REPO=%%~fI"
set "PKG_DIR=%~dp0"
set "ANDROID_DIR=%REPO%\platforms\android"
set "DIST_DIR=%REPO%\dist"
set "JNI_DIR=%ANDROID_DIR%\src\main\jniLibs"

set "ABI=universal"
set "VERSION="
set "VERSION_CODE="
set "KEY_CONFIG="
set "BUILD_MODE=release"
set "SKIP_RUST=0"
set "NO_PAUSE=0"
set "RC=1"

:parse_args
if "%~1"=="" goto :args_done
if /i "%~1"=="--abi" (
    set "ABI=%~2"
    shift & shift
    goto :parse_args
)
if /i "%~1"=="--version" (
    set "VERSION=%~2"
    shift & shift
    goto :parse_args
)
if /i "%~1"=="--version-code" (
    set "VERSION_CODE=%~2"
    shift & shift
    goto :parse_args
)
if /i "%~1"=="--keystore" (
    set "KEY_CONFIG=%~2"
    shift & shift
    goto :parse_args
)
if /i "%~1"=="--debug" (
    set "BUILD_MODE=debug"
    shift
    goto :parse_args
)
if /i "%~1"=="--skip-rust" (
    set "SKIP_RUST=1"
    shift
    goto :parse_args
)
if /i "%~1"=="--no-pause" (
    set "NO_PAUSE=1"
    shift
    goto :parse_args
)
if /i "%~1"=="--help" goto :usage
if /i "%~1"=="-h" goto :usage
echo ERROR: Opsi tidak dikenal: %~1
goto :usage

:usage
echo Penggunaan:
echo   packaging\android\package-android.bat [opsi]
echo.
echo Opsi:
echo   --abi ^<arm64-v8a^|x86_64^|universal^>   Target ABI (default: universal)
echo   --version ^<semver^>                   Override versionName (default: dari Cargo.toml)
echo   --version-code ^<angka^>               Override versionCode (default: dari build.gradle)
echo   --keystore ^<path^>                    Path ke keystore.properties
echo   --debug                              Build APK debug tanpa signing keystore
echo   --skip-rust                          Lewati kompilasi cargo-ndk (pakai .so yang ada)
echo   --no-pause                           Jangan pause di akhir eksekusi
exit /b 1

:args_done
if /i not "%ABI%"=="arm64-v8a" if /i not "%ABI%"=="x86_64" if /i not "%ABI%"=="universal" (
    echo ERROR: --abi harus salah satu dari: arm64-v8a, x86_64, universal.
    goto :finish
)

if defined JAVA_HOME (
    set "PATH=%JAVA_HOME%\bin;%PATH%"
)

REM Baca local.properties di packaging\android\ jika ada (sdk.dir & ndk.version)
set "LOCAL_PROPS=%PKG_DIR%local.properties"
set "NDK_VER="
if exist "%LOCAL_PROPS%" (
    for /f "usebackq tokens=1,* delims==" %%A in ("%LOCAL_PROPS%") do (
        if /i "%%A"=="sdk.dir" set "PROP_SDK=%%B"
        if /i "%%A"=="ndk.version" set "NDK_VER=%%B"
    )
)
if defined PROP_SDK (
    set "PROP_SDK=%PROP_SDK:\\=\%"
    set "PROP_SDK=%PROP_SDK:\:=:%"
    set "ANDROID_HOME=%PROP_SDK%"
)
if not defined ANDROID_HOME set "ANDROID_HOME=%ANDROID_SDK_ROOT%"
if not defined ANDROID_HOME set "ANDROID_HOME=%LOCALAPPDATA%\Android\Sdk"
if not exist "%ANDROID_HOME%" (
    echo ERROR: Android SDK tidak ditemukan. Atur ANDROID_HOME atau packaging\android\local.properties.
    goto :finish
)
set "ANDROID_SDK_ROOT=%ANDROID_HOME%"

if defined NDK_VER (
    set "ANDROID_NDK_HOME=%ANDROID_HOME%\ndk\%NDK_VER%"
)
if not defined ANDROID_NDK_HOME set "ANDROID_NDK_HOME=%ANDROID_HOME%\ndk\27.0.12077973"
if not exist "%ANDROID_NDK_HOME%\source.properties" (
    for /f "delims=" %%D in ('dir /b /ad /o-n "%ANDROID_HOME%\ndk" 2^>nul') do (
        if not exist "%ANDROID_NDK_HOME%\source.properties" (
            if exist "%ANDROID_HOME%\ndk\%%D\source.properties" set "ANDROID_NDK_HOME=%ANDROID_HOME%\ndk\%%D"
        )
    )
)
if not exist "%ANDROID_NDK_HOME%\source.properties" (
    echo ERROR: Android NDK tidak ditemukan. Pasang NDK r27 atau atur ANDROID_NDK_HOME / local.properties.
    goto :finish
)

REM Resolve versi default dari Cargo.toml bila --version tidak diberikan
if defined VERSION goto :version_ready
for /f "usebackq tokens=1,2 delims== " %%A in ("%REPO%\Cargo.toml") do (
    if not defined VERSION if "%%A"=="version" set "VERSION=%%~B"
)
:version_ready
if not defined VERSION set "VERSION=0.15.0"

REM Resolve keystore.properties untuk mode release
set "GRADLE_SIGN_ARG="
if /i not "%BUILD_MODE%"=="release" goto :signing_ready
if defined REQKIT_ANDROID_KEYSTORE_PATH goto :signing_ready
if not defined KEY_CONFIG if exist "%PKG_DIR%keystore.properties" set "KEY_CONFIG=%PKG_DIR%keystore.properties"
if not defined KEY_CONFIG if exist "%REPO%\keystore.properties" set "KEY_CONFIG=%REPO%\keystore.properties"
if not defined KEY_CONFIG for %%I in ("%REPO%\..") do if exist "%%~fI\keystore.properties" set "KEY_CONFIG=%%~fI\keystore.properties"
if not defined KEY_CONFIG (
    echo ERROR: keystore.properties tidak ditemukan.
    echo Salin packaging\android\keystore.properties.example menjadi packaging\android\keystore.properties,
    echo atau berikan --keystore ^<path^>, atau atur REQKIT_ANDROID_KEYSTORE_PATH/PASSWORD/ALIAS.
    goto :finish
)
if not exist "%KEY_CONFIG%" (
    echo ERROR: File keystore.properties tidak ditemukan: %KEY_CONFIG%
    goto :finish
)
set "GRADLE_SIGN_ARG=-PreqkitSigningFile=%KEY_CONFIG%"
:signing_ready

REM Cari apksigner terbaru di build-tools
set "SIGNER="
for /f "delims=" %%B in ('dir /b /ad /o-n "%ANDROID_HOME%\build-tools" 2^>nul') do (
    if not defined SIGNER (
        if exist "%ANDROID_HOME%\build-tools\%%B\apksigner.bat" set "SIGNER=%ANDROID_HOME%\build-tools\%%B\apksigner.bat"
    )
)
if /i "%BUILD_MODE%"=="release" if not defined SIGNER (
    echo ERROR: apksigner.bat tidak ditemukan di %ANDROID_HOME%\build-tools.
    goto :finish
)

echo ==================================================
echo ReqKit Android Tablet Packaging
echo   Mode    : %BUILD_MODE%
echo   Version : %VERSION%
echo   ABI     : %ABI%
echo   SDK     : %ANDROID_HOME%
echo   NDK     : %ANDROID_NDK_HOME%
if defined KEY_CONFIG echo   Keystore: %KEY_CONFIG%
echo ==================================================

pushd "%REPO%" || goto :finish

if "%SKIP_RUST%"=="1" (
    echo [1/3] Melewati kompilasi Rust (--skip-rust^)...
) else (
    where cargo-ndk >nul 2>nul
    if errorlevel 1 (
        echo ERROR: cargo-ndk belum terpasang. Jalankan: cargo install cargo-ndk
        goto :done
    )
    if exist "%JNI_DIR%" rmdir /s /q "%JNI_DIR%"
    mkdir "%JNI_DIR%" 2>nul

    set "CMAKE_GENERATOR=Ninja"
    set "CMAKE_TOOLCHAIN_FILE=%ANDROID_NDK_HOME%\build\cmake\android.toolchain.cmake"
    set "ANDROID_NDK=%ANDROID_NDK_HOME%"
    set "ANDROID_PLATFORM=android-26"

    set "CARGO_PROFILE=--release"
    if /i "%BUILD_MODE%"=="debug" set "CARGO_PROFILE="

    if /i "%ABI%"=="universal" (
        echo [1/3] Kompilasi Rust reqkit-app untuk arm64-v8a dan x86_64...
        cargo ndk -P 26 -t arm64-v8a -t x86_64 -o platforms/android/src/main/jniLibs build -p reqkit-app %CARGO_PROFILE% --locked
    ) else (
        echo [1/3] Kompilasi Rust reqkit-app untuk %ABI%...
        cargo ndk -P 26 -t %ABI% -o platforms/android/src/main/jniLibs build -p reqkit-app %CARGO_PROFILE% --locked
    )
    if errorlevel 1 goto :done
)

if /i "%ABI%"=="universal" (
    if not exist "%JNI_DIR%\arm64-v8a\libreqkit.so" (echo ERROR: libreqkit.so arm64-v8a tidak ditemukan.& goto :done)
    if not exist "%JNI_DIR%\x86_64\libreqkit.so" (echo ERROR: libreqkit.so x86_64 tidak ditemukan.& goto :done)
) else (
    if not exist "%JNI_DIR%\%ABI%\libreqkit.so" (echo ERROR: libreqkit.so %ABI% tidak ditemukan.& goto :done)
)

set "GRADLE_TASK=assembleRelease"
if /i "%BUILD_MODE%"=="debug" set "GRADLE_TASK=assembleDebug"

set "GRADLE_VER_ARG=-PreqkitVersionName=%VERSION%"
set "GRADLE_CODE_ARG="
if defined VERSION_CODE set "GRADLE_CODE_ARG=-PreqkitVersionCode=%VERSION_CODE%"

echo [2/3] Menjalankan Gradle %GRADLE_TASK%...
if defined GRADLE_SIGN_ARG (
    call "%ANDROID_DIR%\gradlew.bat" -p "%ANDROID_DIR%" --console=plain --no-configuration-cache "%GRADLE_VER_ARG%" %GRADLE_CODE_ARG% "%GRADLE_SIGN_ARG%" %GRADLE_TASK%
) else (
    call "%ANDROID_DIR%\gradlew.bat" -p "%ANDROID_DIR%" --console=plain --no-configuration-cache "%GRADLE_VER_ARG%" %GRADLE_CODE_ARG% %GRADLE_TASK%
)
if errorlevel 1 goto :done

echo [3/3] Memverifikasi dan menyalin APK ke dist\...
set "ABI_LABEL=%ABI%"
if /i "%ABI%"=="arm64-v8a" set "ABI_LABEL=arm64"

powershell.exe -NoLogo -NoProfile -NonInteractive -Command ^
  "$ErrorActionPreference='Stop';" ^
  "$mode=$env:BUILD_MODE; $dir=Join-Path $env:ANDROID_DIR ('build\outputs\apk\'+$mode);" ^
  "$meta=Get-Content -LiteralPath (Join-Path $dir 'output-metadata.json') -Raw | ConvertFrom-Json;" ^
  "if($meta.elements.Count -ne 1){throw 'Metadata APK tidak sesuai.'};" ^
  "$item=$meta.elements[0]; $apk=Join-Path $dir $item.outputFile;" ^
  "if($mode -eq 'release'){" ^
  "  if($item.outputFile -match 'unsigned'){throw 'APK release belum ditandatangani. Periksa keystore.properties.'};" ^
  "  & $env:SIGNER verify --verbose $apk; if($LASTEXITCODE -ne 0){throw 'Verifikasi tanda tangan APK gagal.'};" ^
  "};" ^
  "$null=[IO.Directory]::CreateDirectory($env:DIST_DIR);" ^
  "$suffix=if($mode -eq 'debug'){'-debug'}else{''};" ^
  "$dest=Join-Path $env:DIST_DIR ('ReqKit-android-tablet-'+$env:ABI_LABEL+'-v'+$item.versionName+$suffix+'.apk');" ^
  "function Get-Sha256($p){$sha=[Security.Cryptography.SHA256]::Create();$s=[IO.File]::OpenRead($p);try{return [BitConverter]::ToString($sha.ComputeHash($s)).Replace('-','').ToLowerInvariant()}finally{$s.Dispose();$sha.Dispose()}};" ^
  "Copy-Item -LiteralPath $apk -Destination $dest -Force;" ^
  "$hash=Get-Sha256 $dest;" ^
  "if($hash -ne (Get-Sha256 $apk)){throw 'Salinan APK tidak cocok.'};" ^
  "Write-Host ('APK   : '+$dest);" ^
  "Write-Host ('SHA256: '+$hash)"
if errorlevel 1 goto :done
set "RC=0"

:done
popd
:finish
if "%RC%"=="0" (
    echo BERHASIL: Packaging Android selesai.
) else (
    echo GAGAL: Periksa pesan kesalahan di atas.
)
if "%NO_PAUSE%"=="0" pause
exit /b %RC%
