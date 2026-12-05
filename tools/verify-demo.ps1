$ErrorActionPreference = 'Stop'
# The demo runs through the bridge, which reads the executable of the dev-opt profile; `npm run core:build` builds the same one.
node tools/cargo.mjs build -p aislide-cli --profile dev-opt
if ($LASTEXITCODE -ne 0) { throw 'CLI build failed' }
$path = node tools/demo.mjs
if ($LASTEXITCODE -ne 0) { throw 'Demo generation failed' }
Write-Output "Generated: $path"
& (Join-Path $PSScriptRoot 'validate-openxml.ps1') -Path $path
& (Join-Path $PSScriptRoot 'verify-powerpoint.ps1') -Path $path