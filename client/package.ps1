# Build both artifacts from the same locked Windows x64 client.
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $compiler = Get-Command makensis.exe -ErrorAction SilentlyContinue
    $nsis = if ($compiler) { $compiler.Source } else { "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
    if (!(Test-Path -LiteralPath $nsis)) { throw 'NSIS 3 is required' }
    $mt = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\mt.exe" |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (!$mt) { throw 'Windows SDK manifest tool is required' }
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $flags = $env:CARGO_ENCODED_RUSTFLAGS
    try {
        $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargoHome\registry=registry"
        cargo build --release --locked -j 8
        if ($LASTEXITCODE) { throw 'Portable build failed' }
    } finally { $env:CARGO_ENCODED_RUSTFLAGS = $flags }
    $dist = [IO.Directory]::CreateDirectory((Join-Path $PSScriptRoot '..\dist')).FullName
    $files = 'TgtDock-Client-Portable-x64.exe','TgtDock-Client-Setup-x64.exe','TgtDock-Client-Notices.txt'
    # Keep GPUI's DPI, common controls and compatibility settings in its single manifest.
    $portable = Join-Path $dist $files[0]
    Copy-Item -LiteralPath 'target\release\tgtdock-client.exe' -Destination $portable
    $manifest = Join-Path $PSScriptRoot 'target\release\client.manifest'
    & $mt.FullName -nologo "-inputresource:$portable;#1" "-out:$manifest"
    if ($LASTEXITCODE) { throw 'Cannot read GPUI manifest' }
    [xml]$xml = Get-Content -Raw -LiteralPath $manifest
    $xml.assembly.trustInfo.security.requestedPrivileges.requestedExecutionLevel.level = 'requireAdministrator'
    $xml.Save($manifest)
    & $mt.FullName -nologo -manifest $manifest "-outputresource:$portable;#1"
    if ($LASTEXITCODE) { throw 'Cannot set administrator requirement' }
    & $mt.FullName -nologo "-inputresource:$portable;#1" "-out:$manifest"
    if ($LASTEXITCODE -or !(Select-String -LiteralPath $manifest -SimpleMatch 'level="requireAdministrator"' -Quiet)) {
        throw 'Client does not require elevation'
    }
    python notices.py
    if ($LASTEXITCODE) { throw 'Notice collection failed' }
    & $nsis /V3 /WX /INPUTCHARSET UTF8 installer.nsi
    if ($LASTEXITCODE) { throw 'Installer build failed' }
    $hashes = foreach ($file in $files) {
        $path = Join-Path $dist $file
        if ((Get-Item $path).Length -eq 0) { throw "Empty artifact: $file" }
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant()
        "$hash  $file"
    }
    [IO.File]::WriteAllText((Join-Path $dist 'TgtDock-Client-SHA256SUMS.txt'), ($hashes -join "`n") + "`n", [Text.Encoding]::ASCII)
} finally { Pop-Location }
