$ErrorActionPreference = "Stop"
Push-Location $PSScriptRoot
try {
    Write-Host "[1/3] 同步中文字库并重新编译 menu.gfx..."
    & "$PSScriptRoot\crates\zrox\menu\build.ps1"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "[2/3] 编译内置 Mod DLL..."
    foreach ($m in @("mods\examples\trainer", "mods\hotload", "mods\examples\kbm")) {
        Push-Location (Join-Path $PSScriptRoot $m)
        try {
            & cargo build --release
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        } finally {
            Pop-Location
        }
    }

    Write-Host "[3/3] 编译 Z-ROX.exe 与 zrox-patch.exe..."
    & cargo build --release -p zrox-patch -p zrox-inject
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "编译完成: target\release\Z-ROX.exe 与 target\release\zrox-patch.exe"
} finally {
    Pop-Location
}
