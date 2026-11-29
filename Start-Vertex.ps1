param([string]$InstallDir = $PSScriptRoot)
$ErrorActionPreference = 'Stop'
$InstallDir = [IO.Path]::GetFullPath($InstallDir)
. (Join-Path $PSScriptRoot 'scripts\vertex-install.ps1')
try {
    $state = Read-VertexState
    if ($state.AutoUpdate -and -not (Get-Process victory,vertex,vertex-axx -ErrorAction SilentlyContinue)) {
        $release = Find-VertexRelease ($state.Flavor)
        if ($release -and $state.Version -and $release.Version -gt [version]$state.Version) {
            $engine = Find-VertexEngine
            if (-not $engine) { throw 'Run Setup again to restore the installed engine.' }
            $download = New-TemporaryFile
            try {
                Get-VertexDownload ($release.Url) ($release.Hash) $download.FullName
                Install-VertexFile $download.FullName $engine
                $state.Version = [string]$release.Version
                Save-VertexState $state
            } finally { Remove-Item -LiteralPath $download.FullName -Force }
        } elseif ($release -and -not $state.Version) {
            $state.Version = [string]$release.Version
            Save-VertexState $state
        }
    }
} catch { Write-Warning "Vertex update skipped. $($_.Exception.Message)" }
$launcher = Join-Path $InstallDir 'Vertex-Launcher.exe'
if (-not (Test-Path -LiteralPath $launcher -PathType Leaf)) { throw "Launcher missing: $launcher" }
Start-Process -FilePath $launcher -WorkingDirectory $InstallDir
