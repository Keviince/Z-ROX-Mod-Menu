$ErrorActionPreference = "Stop"
Push-Location $PSScriptRoot
try {
    $py = if (Get-Command python3 -ErrorAction SilentlyContinue) { "python3" } else { "python" }
    & $py sync_cn_font.py --download-fonts --verify-fonts
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    & haxe -cp . -main Menu -swf menu.swf -swf-version 10 -D swf-header=1920:1080:30:000000 -D no-swf-compress `
        -D swf-script-timeout=5 --macro 'addGlobalMetadata("flash.Boot", "@:build(MenuBuild.rootFields())", false)' @args
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    & $py -I swf2gfx.py menu.swf menu.gfx
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $PSScriptRoot "menu.gfx"))
    $hdr = [System.Text.Encoding]::ASCII.GetString($bytes[0..2])
    if ($hdr -ne "GFX") {
        throw "Unexpected menu.gfx header: $hdr"
    }
    Write-Host ("menu.gfx: {0} bytes, header {1}" -f $bytes.Length, $hdr)
} finally {
    Pop-Location
}
