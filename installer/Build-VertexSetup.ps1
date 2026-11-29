param(
    [string]$Source = 'D:\Vertex\source',
    [string]$Launcher = 'D:\Vertex\runtime\Vertex-Launcher.exe',
    [string]$Engine = 'D:\Vertex\runtime\bin\vertex-axx.exe',
    [string]$DiagnosticsEngine,
    [string]$Output = (Join-Path $PSScriptRoot 'Vertex-Setup.exe')
)
$ErrorActionPreference = 'Stop'
$output = [IO.Path]::GetFullPath($Output)
$files = [ordered]@{
    'Vertex-Launcher.exe' = $Launcher
    'bin/victory.exe' = $Engine
    'LICENSE' = Join-Path $Source 'LICENSE'
    'Start-Vertex.cmd' = Join-Path $Source 'Start-Vertex.cmd'
    'Start-Vertex.ps1' = Join-Path $Source 'Start-Vertex.ps1'
    'Setup-Vertex.ps1' = Join-Path $Source 'Setup-Vertex.ps1'
    'scripts/vertex-install.ps1' = Join-Path $Source 'scripts/vertex-install.ps1'
}
if ($DiagnosticsEngine) { $files['diagnostics.exe'] = $DiagnosticsEngine }
$compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
$flags = @('/nologo','/target:winexe','/platform:x64','/optimize+',
    '/reference:System.Windows.Forms.dll','/reference:System.Drawing.dll',"/out:$output")
foreach ($entry in $files.GetEnumerator()) {
    $file = (Resolve-Path -LiteralPath $entry.Value).Path
    $flags += "/resource:$file,$($entry.Key)"
}
& $compiler @flags (Join-Path $PSScriptRoot 'VertexSetup.cs')
if ($LASTEXITCODE) { throw "Installer build failed ($LASTEXITCODE)." }
Get-FileHash -LiteralPath $output -Algorithm SHA256
