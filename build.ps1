param([switch]$Test)
$ErrorActionPreference='Stop'
Push-Location -LiteralPath $PSScriptRoot
try{
    $rc=Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\*\x64\rc.exe' | Sort-Object FullName -Descending | Select-Object -First 1
    if ($rc) {$env:RC=$rc.FullName}
    if ($Test) {
        & cargo test --offline -- --test-threads=1
        if ($LASTEXITCODE) {throw 'Tests failed'}
    }
    & cargo build --release --offline
    if ($LASTEXITCODE) {throw 'Build failed'}
    Get-Item -LiteralPath .\target\release\Qingzhou.exe | Select-Object Name,Length
}finally{Pop-Location}
