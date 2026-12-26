# Builds conjure and puts it in the plugin and on the PATH.
$ErrorActionPreference = 'Stop'
# A short path: the linker cannot handle very long ones.
$out = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$env:TEMP\conjure-target" }
& "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release --manifest-path "$PSScriptRoot\Cargo.toml" --target-dir $out
if ($LASTEXITCODE) { exit $LASTEXITCODE }
New-Item -ItemType Directory -Force "$PSScriptRoot\plugin\server" | Out-Null
foreach ($to in "$PSScriptRoot\plugin\server", "$env:USERPROFILE\.cargo\bin") {
    # Windows will not overwrite a program that is running, but it will rename it.
    Get-ChildItem $to -Filter 'conjure.old-*.exe' | Remove-Item -ErrorAction SilentlyContinue
    if (Test-Path "$to\conjure.exe") { Rename-Item "$to\conjure.exe" "conjure.old-$(Get-Date -Format yyyyMMddHHmmss).exe" }
    Copy-Item "$out\release\conjure.exe" $to
}
Remove-Item "$PSScriptRoot\plugin\server\conjure.old-*.exe" -ErrorAction SilentlyContinue
