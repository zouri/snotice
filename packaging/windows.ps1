#Requires -Version 7.0
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
$stage = $null
try {
    if (-not $IsWindows) { throw 'Run this script on Windows with the Rust MSVC toolchain.' }
    $hostInfo = cargo -Vv
    if ($LASTEXITCODE -ne 0 -or $hostInfo -notcontains 'host: x86_64-pc-windows-msvc') {
        throw 'Expected an x86_64-pc-windows-msvc host.'
    }
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
    $version = ($metadata.packages | Where-Object name -eq 'snotice').version
    if (-not $version) { throw 'Cannot determine SNotice version' }

    cargo build --release --locked -p snotice --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    $exe = Join-Path $metadata.target_directory 'x86_64-pc-windows-msvc/release/snotice.exe'
    $dist = if ($env:SNOTICE_DIST_DIR) { $env:SNOTICE_DIST_DIR } else { 'dist' }
    $dist = (New-Item -ItemType Directory -Force -Path $dist).FullName
    $stage = Join-Path $dist ([guid]::NewGuid().ToString())
    $bundle = New-Item -ItemType Directory -Path (Join-Path $stage 'SNotice')
    Copy-Item -LiteralPath $exe -Destination (Join-Path $bundle.FullName 'SNotice.exe')
    Copy-Item -LiteralPath 'assets/effects/CREDITS.txt' -Destination $bundle.FullName
    $name = "SNotice-$version-windows-x64.zip"
    $archive = Join-Path $stage $name
    Compress-Archive -LiteralPath $bundle.FullName -DestinationPath $archive

    $verify = Join-Path $stage 'verify'
    Expand-Archive -LiteralPath $archive -DestinationPath $verify
    $app = Join-Path $verify 'SNotice/SNotice.exe'
    if ((Get-FileHash $app).Hash -ne (Get-FileHash $exe).Hash -or
        (Get-FileHash "$verify/SNotice/CREDITS.txt").Hash -ne (Get-FileHash 'assets/effects/CREDITS.txt').Hash) {
        throw 'Archive contents differ from the release files'
    }
    $output = Join-Path $stage 'version.txt'
    $process = Start-Process -FilePath $app -ArgumentList '--version' -PassThru -Wait -RedirectStandardOutput $output
    if ($process.ExitCode -ne 0 -or (Get-Content $output -Raw).Trim() -ne "SNotice $version") {
        throw 'Packaged executable failed its version check'
    }
    $files = @($archive)
    if ($env:SNOTICE_INSTALLER -eq '1') {
        $compiler = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6/ISCC.exe'
        if (-not (Test-Path $compiler)) { $compiler = (Get-Command ISCC.exe).Source }
        & $compiler "/DVersion=$version" "/DBundle=$($bundle.FullName)" "/O$stage" 'packaging/windows/setup.iss'
        if ($LASTEXITCODE -ne 0) { throw 'Inno Setup compilation failed' }
        $files += Join-Path $stage "SNotice-$version-windows-x64-setup.exe"
    }
    foreach ($file in $files) {
        $name = Split-Path $file -Leaf
        $hash = (Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant()
        Set-Content -LiteralPath "$file.sha256" -Value "$hash  $name" -Encoding ascii
        Move-Item -LiteralPath $file, "$file.sha256" -Destination $dist -Force
        Write-Output (Join-Path $dist $name)
    }
} finally {
    if ($stage -and (Test-Path -LiteralPath $stage)) {
        Remove-Item -LiteralPath $stage -Force -Recurse
    }
    Pop-Location
}
