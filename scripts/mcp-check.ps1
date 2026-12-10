# Agent access check (AC12): runs the release chronicle-cli against a private, empty home, as
# one-shot commands and as an MCP server over standard input and output. No recorder is started
# and the real time record is not touched.
#   powershell -ExecutionPolicy Bypass -File scripts/mcp-check.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$cli = Join-Path $root 'target\release\chronicle-cli.exe'
if (-not (Test-Path $cli)) { throw 'Run pnpm build:all first.' }

$env:CHRONICLE_HOME = Join-Path $env:TEMP "ch-mcp-$PID"
$env:CHRONICLE_AGENT = $null
New-Item -ItemType Directory -Force $env:CHRONICLE_HOME | Out-Null
try {
    node (Join-Path $PSScriptRoot 'mcp-probe.mjs') $cli
    $probeExit = $LASTEXITCODE
}
finally {
    Remove-Item -Recurse -Force $env:CHRONICLE_HOME -ErrorAction SilentlyContinue
}
exit $probeExit
