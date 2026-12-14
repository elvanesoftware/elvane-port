# Fails (exit 1) if the product still mentions "iloader" outside the allowed places.
# Allowed: src/pages/About.tsx, src/locales/en.json, and the isideload crate name (which does not contain the word).
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$targets = @('src', 'src-tauri/src', 'src-tauri/tauri.conf.json', 'index.html', 'package.json')
$allowed = @('src/pages/About.tsx', 'src/locales/en.json', 'src/components/MigrateDialog.tsx', 'src-tauri/src/migrate.rs')
# anisette.rs lists two server hostnames that contain the word; those exact hostnames are allowed there only.
$allowedHostLines = @{ 'src-tauri/src/anisette.rs' = @('ani.iloader.app', 'ani2.iloader.app') }

$hits = @()
foreach ($t in $targets) {
    $path = Join-Path $root $t
    if (-not (Test-Path $path)) { continue }
    $files = if ((Get-Item $path).PSIsContainer) { Get-ChildItem $path -Recurse -File } else { Get-Item $path }
    foreach ($f in $files) {
        $rel = $f.FullName.Substring($root.Length + 1).Replace('\', '/')
        if ($allowed | Where-Object { $rel.StartsWith($_) }) { continue }
        if ($f.Extension -in '.png', '.ico', '.icns') { continue }
        $found = Select-String -Path $f.FullName -Pattern 'iloader' -CaseSensitive:$false
        foreach ($m in $found) {
            if ($allowedHostLines.ContainsKey($rel)) {
                $rest = $m.Line
                foreach ($h in $allowedHostLines[$rel]) { $rest = $rest.Replace("`"$h`"", '') }
                if ($rest -notmatch 'iloader') { continue }
            }
            $hits += "${rel}:$($m.LineNumber): $($m.Line.Trim())"
        }
    }
}
if ($hits.Count -gt 0) {
    Write-Host 'Branding check FAILED. Found "iloader" in:'
    $hits | ForEach-Object { Write-Host "  $_" }
    exit 1
}
Write-Host 'Branding check passed.'
exit 0
