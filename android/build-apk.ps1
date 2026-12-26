param(
    [ValidatePattern('^[A-Za-z0-9_-]+\.apk$')]
    [string]$ApkName = "WayDial-debug.apk"
)

$ErrorActionPreference = "Stop"

$androidRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$sdkDir = if ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } elseif ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { "$env:LOCALAPPDATA\Android\Sdk" }
$jdkDir = if ($env:JAVA_HOME) { $env:JAVA_HOME } else {
    $found = Get-ChildItem "C:\Program Files\Microsoft\jdk-21*" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($found) { $found.FullName } else { throw "JDK 21 not found. Set JAVA_HOME." }
}
$toolsDir = Join-Path $sdkDir "build-tools\34.0.0"
$platformJar = Join-Path $sdkDir "platforms\android-34\android.jar"
$versions = Join-Path $androidRoot ".build"
$sourceRoot = Join-Path $androidRoot "app\src\main"

$env:JAVA_HOME = $jdkDir
$env:Path = "$jdkDir\bin;$env:Path"

New-Item -ItemType Directory -Force -Path $versions | Out-Null
$staging = Join-Path $versions ("package." + [System.Guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Force -Path "$staging\classes", "$staging\dex", "$staging\assets" | Out-Null

try {
    Copy-Item -Recurse -Force "$sourceRoot\assets\*" "$staging\assets\"

    & "$toolsDir\aapt2.exe" compile --dir "$sourceRoot\res" -o "$staging\resources.zip"
    if ($LASTEXITCODE -ne 0) { throw "aapt2 compile failed" }

    & "$toolsDir\aapt2.exe" link -I $platformJar --manifest "$sourceRoot\AndroidManifest.xml" `
        -0 wdh -A "$staging\assets" -o "$staging\unsigned.apk" "$staging\resources.zip"
    if ($LASTEXITCODE -ne 0) { throw "aapt2 link failed" }

    $javaFiles = Get-ChildItem "$sourceRoot\java\vn\waydial\app\*.java" | Select-Object -ExpandProperty FullName
    foreach ($aidlFile in Get-ChildItem "$sourceRoot\aidl\com\wazemod\api\*.aidl") {
        & "$toolsDir\aidl.exe" "-p$sdkDir\platforms\android-34\framework.aidl" "-I$sourceRoot\aidl" "-o$staging\generated" $aidlFile.FullName
        if ($LASTEXITCODE -ne 0) { throw "AIDL failed" }
    }
    $javaFiles += Get-ChildItem "$staging\generated" -Recurse -Filter *.java | Select-Object -ExpandProperty FullName
    & "$jdkDir\bin\javac.exe" --release 8 -encoding UTF-8 -classpath $platformJar -d "$staging\classes" @javaFiles
    if ($LASTEXITCODE -ne 0) { throw "javac failed" }

    & "$jdkDir\bin\jar.exe" cf "$staging\classes.jar" -C "$staging\classes" .
    if ($LASTEXITCODE -ne 0) { throw "jar failed" }

    $r8Jar = Join-Path $versions "r8-8.10.24.jar"
    if (-not (Test-Path $r8Jar) -or (Get-Item $r8Jar).Length -eq 0) {
        curl.exe -fLsS "https://dl.google.com/dl/android/maven2/com/android/tools/r8/8.10.24/r8-8.10.24.jar" -o "$staging\r8.jar"
        if ($LASTEXITCODE -ne 0) { throw "Failed to download R8" }
        Move-Item -Force "$staging\r8.jar" $r8Jar
    }

    & "$jdkDir\bin\java.exe" -cp $r8Jar com.android.tools.r8.D8 --min-api 26 --lib $platformJar `
        --output "$staging\dex" "$staging\classes.jar"
    if ($LASTEXITCODE -ne 0) { throw "D8 failed" }

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [System.IO.Compression.ZipFile]::Open("$staging\unsigned.apk", [System.IO.Compression.ZipArchiveMode]::Update)
    try {
        $toFix = @($archive.Entries | Where-Object { $_.FullName -like "*\*" })
        foreach ($entry in $toFix) {
            $normName = $entry.FullName -replace '\\', '/'
            $ms = New-Object System.IO.MemoryStream
            $inStream = $entry.Open()
            try { $inStream.CopyTo($ms) } finally { $inStream.Dispose() }
            $entry.Delete()
            $compression = if ($normName.EndsWith(".wdh")) { "NoCompression" } else { "Optimal" }
            $newEntry = $archive.CreateEntry($normName, [System.IO.Compression.CompressionLevel]$compression)
            $outStream = $newEntry.Open()
            try { $ms.Position = 0; $ms.CopyTo($outStream) } finally { $outStream.Dispose(); $ms.Dispose() }
        }
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, "$staging\dex\classes.dex", "classes.dex") | Out-Null
    } finally {
        $archive.Dispose()
    }

    & "$toolsDir\zipalign.exe" -p -f 4 "$staging\unsigned.apk" "$staging\aligned.apk"
    if ($LASTEXITCODE -ne 0) { throw "zipalign failed" }

    $keystore = Join-Path $versions "debug.keystore"
    if (-not (Test-Path $keystore)) {
        & "$jdkDir\bin\keytool.exe" -genkeypair -keystore $keystore -storepass android `
            -alias androiddebugkey -keypass android -keyalg RSA -keysize 2048 `
            -validity 10000 -dname "CN=WayDial Android Debug,O=Android,C=US" | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "keytool failed" }
    }

    $outApk = Join-Path $androidRoot $ApkName
    & "$toolsDir\apksigner.bat" sign --ks $keystore --ks-pass pass:android `
        --out "$staging\WayDial-debug.apk" "$staging\aligned.apk"
    if ($LASTEXITCODE -ne 0) { throw "apksigner sign failed" }

    & "$toolsDir\apksigner.bat" verify --verbose "$staging\WayDial-debug.apk"
    if ($LASTEXITCODE -ne 0) { throw "apksigner verify failed" }

    Move-Item -Force "$staging\WayDial-debug.apk" $outApk
    Write-Output $outApk
} finally {
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $staging
}
