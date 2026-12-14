# Dot-source: . .\scripts\env.ps1
$env:CARGO_HOME = 'E:\Rust\cargo'
$env:RUSTUP_HOME = 'E:\Rust\rustup'
$env:PATH = "E:\Rust\cargo\bin;$env:PATH"
$vcvars = 'E:\VSBuildTools\VC\Auxiliary\Build\vcvars64.bat'
cmd /c "`"$vcvars`" >nul && set" | ForEach-Object {
    $i = $_.IndexOf('=')
    if ($i -gt 0) {
        Set-Item -Path ("Env:" + $_.Substring(0, $i)) -Value $_.Substring($i + 1)
    }
}
