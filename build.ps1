# The one build command for the desktop app.
#
# Every earlier attempt to make this faster made it slower. `CARGO_INCREMENTAL`
# and `RUSTFLAGS` are part of cargo's fingerprint, so either one invalidates all
# 991 dependencies and turns a three-minute build into a full rebuild; `-j 1`
# runs that rebuild on one core; and a second `CARGO_TARGET_DIR` splits the cache
# in half. Keep this file boring: one target directory, no RUSTFLAGS, incremental
# left on. Extra cargo arguments are forwarded, e.g.
#
#   .\build.ps1                       # debug build of the app
#   .\build.ps1 --timings             # same, plus target/cargo-timings/
#   .\build.ps1 -p bongocat-kurocat   # only one crate
$ErrorActionPreference = 'Continue'
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
Remove-Item Env:CARGO_INCREMENTAL -ErrorAction SilentlyContinue
# vendor/cubism/5-r.5/Core is a gitignored commercial SDK that is not on this
# machine; ADR 0103 says a build without it must be opted into explicitly.
$env:BONGCAT_LIVE2D_STUB = '1'
Set-Location (Join-Path $PSScriptRoot 'desktop')

$cargoArgs = @('build', '-j', '6') + $args
if (-not ($args -match '^(-p|--package)$')) {
    $cargoArgs += @('-p', 'bongocat-app')
}

# Cargo writes its progress and warnings to stderr. Some agent shells (and
# PowerShell wrappers around them) treat a native command's stderr as a failure
# and kill the build halfway through, which is why a three-minute build can look
# like it "ran forever". Merge stderr into stdout inside cmd.exe — this script
# then only ever emits ordinary stdout — and keep the full output in a log so a
# caller can poll it instead of killing the process.
$log = Join-Path $PSScriptRoot 'desktop\target\build-last.log'
New-Item -ItemType Directory -Force -Path (Split-Path $log) | Out-Null
$argLine = ($cargoArgs | ForEach-Object {
    if ($_ -match '\s') { '"' + $_ + '"' } else { $_ }
}) -join ' '

$sw = [Diagnostics.Stopwatch]::StartNew()
cmd /c "cargo $argLine 2>&1" | Tee-Object -FilePath $log
$code = $LASTEXITCODE
"EXIT=$code elapsed=$([math]::Round($sw.Elapsed.TotalSeconds, 1))s log=$log"
