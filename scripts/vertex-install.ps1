function Find-VertexEngine {
    param([switch]$ForInstall)
    foreach ($directory in $InstallDir, (Join-Path $InstallDir 'bin')) {
        foreach ($name in 'vertex.exe','victory.exe','vertex-axx.exe') {
            $path = Join-Path $directory $name
            if (Test-Path -LiteralPath $path -PathType Leaf) { return $path }
        }
    }
    if ($ForInstall) { return (Join-Path $InstallDir 'bin\victory.exe') }
}
function Read-VertexState {
    $path = Join-Path $InstallDir 'vertex-updates.json'
    if (Test-Path -LiteralPath $path -PathType Leaf) {
        return (Get-Content -LiteralPath $path -Raw | ConvertFrom-Json)
    }
    return [pscustomobject]@{ AutoUpdate = $false; Flavor = ''; Version = '' }
}
function Save-VertexState($State) {
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    $path = Join-Path $InstallDir 'vertex-updates.json'
    [IO.File]::WriteAllText($path, ($State | ConvertTo-Json))
}
function Find-VertexRelease([string]$Flavor) {
    if ($Flavor -notin 'standard','diagnostics') { throw 'Unknown Vertex build flavor.' }
    $name = "victory-$Flavor.exe"
    $headers = @{ 'User-Agent' = 'Vertex-Setup'; Accept = 'application/vnd.github+json' }
    $releases = Invoke-RestMethod 'https://api.github.com/repos/proneonn/Vertex/releases?per_page=30' -Headers $headers -TimeoutSec 8
    $candidates = foreach ($release in $releases) {
        if ($release.draft -or $release.prerelease -or $release.tag_name -notmatch '^v(\d+\.\d+\.\d+)$') { continue }
        $version = [version]$Matches[1]
        $asset = $release.assets | Where-Object name -EQ $name | Select-Object -First 1
        if ($asset -and $asset.digest -match '^sha256:([a-f0-9]{64})$') {
            [pscustomobject]@{
                Version = $version
                Url = "https://github.com/proneonn/Vertex/releases/download/$($release.tag_name)/$name"
                Hash = $Matches[1]
            }
        }
    }
    $candidates | Sort-Object Version -Descending | Select-Object -First 1
}
function Get-VertexDownload([string]$Uri, [string]$Sha256, [string]$Destination) {
    Invoke-WebRequest -Uri $Uri -OutFile $Destination -UseBasicParsing -TimeoutSec 60
    if ((Get-FileHash -LiteralPath $Destination -Algorithm SHA256).Hash -ne $Sha256) { throw 'Download checksum mismatch.' }
}
function Install-VertexFile([string]$Source, [string]$Destination) {
    if (Get-Process victory,vertex,vertex-axx -ErrorAction SilentlyContinue) { throw 'Close the game before updating Vertex files.' }
    $dir = Split-Path -Parent $Destination
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    $id = [guid]::NewGuid()
    $stage = "$Destination.$id.tmp"
    try {
        [IO.File]::Copy($Source, $stage)
        if ([IO.File]::Exists($Destination)) {
            $backup = "$Destination.$id.bak"
            [IO.File]::Move($Destination, $backup)
            try { [IO.File]::Move($stage, $Destination) }
            catch {
                [IO.File]::Move($backup, $Destination)
                throw
            }
        }
        else { [IO.File]::Move($stage, $Destination) }
    } finally { if ([IO.File]::Exists($stage)) { [IO.File]::Delete($stage) } }
}
