# Puts the built program into the files people download, in `dist`.
param([Parameter(Mandatory)] [string] $Exe)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$dist = Join-Path $root 'dist'
$work = Join-Path ([IO.Path]::GetTempPath()) "conjure-$([guid]::NewGuid())"
New-Item -ItemType Directory -Force $dist, "$work\conjure\.claude-plugin", "$work\mcpb\server" | Out-Null

# The licenses of everything built into the program.
$meta = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc --manifest-path "$root\Cargo.toml" | ConvertFrom-Json
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$credits = foreach ($p in $meta.packages | Where-Object source | Sort-Object name, version) {
    "=" * 78; "$($p.name) $($p.version)  ($($p.license))  $($p.repository)"; ""
    $folder = Split-Path $p.manifest_path
    Get-ChildItem $folder -File | Where-Object Name -Match '^(licen[sc]e|copying|copyright|notice|unlicense)' | ForEach-Object { [IO.File]::ReadAllText($_.FullName); "" }
}
# Those whose packages leave the text out, and Microsoft's loader inside webview2-com.
$credits += Get-ChildItem "$PSScriptRoot\licenses" | ForEach-Object { "=" * 78; $_.BaseName; ""; [IO.File]::ReadAllText($_.FullName) }
[IO.File]::WriteAllLines("$work\THIRD-PARTY-LICENSES.txt", [string[]]$credits)

Copy-Item "$root\plugin" "$work\conjure\plugin" -Recurse -Exclude '*.exe'
New-Item -ItemType Directory -Force "$work\conjure\plugin\server" | Out-Null
Copy-Item $Exe "$work\conjure\plugin\server\conjure.exe"
Copy-Item "$PSScriptRoot\marketplace.json" "$work\conjure\.claude-plugin\"
Copy-Item "$root\LICENSE", "$work\THIRD-PARTY-LICENSES.txt" "$work\conjure\"
Compress-Archive "$work\conjure" "$dist\conjure-plugin.zip" -Force

Copy-Item "$root\mcpb\manifest.json", "$root\mcpb\icon.png", "$root\LICENSE", "$work\THIRD-PARTY-LICENSES.txt" "$work\mcpb\"
Copy-Item $Exe "$work\mcpb\server\conjure.exe"
npx --yes '@anthropic-ai/mcpb@2.1.2' pack "$work\mcpb" "$dist\conjure.mcpb"
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Remove-Item -Recurse $work
