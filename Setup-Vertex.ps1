param(
    [string]$InstallDir = $PSScriptRoot,
    [string]$SourceDir = $PSScriptRoot,
    [switch]$BuildEngine,
    [switch]$Diagnostics,
    [string]$DlssSdk,
    [switch]$BuildGlyphs,
    [ValidateSet('standard','diagnostics')][string]$UpdateFlavor,
    [ValidateSet('On','Off')][string]$AutoUpdate
)
$ErrorActionPreference = 'Stop'
if ($Diagnostics -and -not $BuildEngine) { throw '-Diagnostics requires -BuildEngine.' }
$InstallDir = [IO.Path]::GetFullPath($InstallDir)
. (Join-Path $PSScriptRoot 'scripts\vertex-install.ps1')
$state = Read-VertexState
if ($BuildEngine) {
    $profile = if ($Diagnostics) { 'diag' } else { 'release' }
    $target = Join-Path $env:TEMP ('vertex-setup-build-' + [guid]::NewGuid())
    $buildArgs = @('build','--locked','--profile',$profile,'-p','victory','--target-dir',$target)
    if ($Diagnostics) { $buildArgs += @('--features','diagnostics') }
    Push-Location -LiteralPath $SourceDir
    try {
        & cargo @buildArgs
        if ($LASTEXITCODE -ne 0) { throw 'Vertex engine build failed.' }
    } finally { Pop-Location }
    Install-VertexFile (Join-Path $target "$profile/victory.exe") (Find-VertexEngine -ForInstall)
    $state.Flavor = if ($Diagnostics) { 'diagnostics' } else { 'standard' }
    $state.Version = ''
    Save-VertexState $state
}
if ($BuildGlyphs) {
    $engine = Find-VertexEngine
    if (-not $engine) { throw 'Install the engine before building the glyph plugin.' }
    $target = Join-Path $env:TEMP ('vertex-glyphs-' + [guid]::NewGuid())
    & (Join-Path $SourceDir 'plugins\glyphs\build.ps1') -Out $target
    Install-VertexFile (Join-Path $target 'release\victory_glyphs.dll') (Join-Path (Split-Path -Parent $engine) 'victory_glyphs.dll')
}
if ($DlssSdk) {
    $runtime = Join-Path $DlssSdk 'lib\Windows_x86_64\rel\nvngx_dlss.dll'
    if (-not (Test-Path -LiteralPath $runtime -PathType Leaf)) { throw "DLSS runtime missing: $runtime" }
    $engine = Find-VertexEngine
    if (-not $engine) { throw 'Install the engine before setting up DLSS.' }
    $dir = Split-Path -Parent $engine
    $bridge = Join-Path $dir 'victory_dlss.dll'
    $download = New-TemporaryFile
    try {
        if (-not (Test-Path -LiteralPath $bridge -PathType Leaf)) {
            Get-VertexDownload 'https://github.com/proneonn/Vertex/releases/download/dlss-v0.1.0/victory_dlss.dll' '3dca18aef5bc854a59a1fac710ed986b055ff64c5215479b96a448c9eb3cfbef' $download.FullName
        }
        if (-not (Test-Path -LiteralPath (Join-Path $dir 'nvngx_dlss.dll') -PathType Leaf)) {
            Install-VertexFile $runtime (Join-Path $dir 'nvngx_dlss.dll')
        }
        if (-not (Test-Path -LiteralPath $bridge -PathType Leaf)) { Install-VertexFile $download.FullName $bridge }
        Write-Host "DLSS files available in $dir"
    } finally { Remove-Item -LiteralPath $download.FullName -Force }
}
if ($UpdateFlavor) {
    if ($BuildEngine -and $UpdateFlavor -ne $state.Flavor) { throw 'The update flavor must match the built engine.' }
    if ($state.Flavor -and $state.Flavor -ne $UpdateFlavor) { throw 'Build the desired engine flavor before switching the update channel.' }
    $state.Flavor = $UpdateFlavor
}
if ($AutoUpdate) {
    if ($AutoUpdate -eq 'On' -and -not (Find-VertexEngine)) { throw 'Install the engine before enabling updates.' }
    if ($AutoUpdate -eq 'On' -and -not $state.Flavor) {
        throw 'Pass -UpdateFlavor standard or -UpdateFlavor diagnostics to match your installed engine.'
    }
    if ($AutoUpdate -eq 'On' -and -not $state.Version) {
        $release = Find-VertexRelease ($state.Flavor)
        $state.Version = if ($release) { [string]$release.Version } else { '0.0.0' }
    }
    $state.AutoUpdate = $AutoUpdate -eq 'On'
    Save-VertexState $state
}
Write-Host "Engine: $(Find-VertexEngine)"
if (-not (Find-VertexEngine)) { Write-Host 'Use -BuildEngine or extract an official portable release.' }
if (-not (Test-Path -LiteralPath (Join-Path $InstallDir 'Vertex-Launcher.exe'))) {
    Write-Host 'Place Vertex-Launcher.exe from the portable release in the install folder.'
}
Write-Host "Automatic engine updates: $([bool]$state.AutoUpdate)"
