param([string]$Exe = "$PSScriptRoot/target/release/drumroom.exe", [int]$Rounds=3)
$ErrorActionPreference='Stop'
$benchDir = (New-Item -ItemType Directory -Force -Path "$PSScriptRoot/target/benchmark").FullName
$oldData=$env:DRUMLESS_DATA
$oldLog=$env:DRUMROOM_BENCH_LOG
$results=@()
try {
    $env:DRUMLESS_DATA=(New-Item -ItemType Directory -Force -Path "$benchDir/empty").FullName
    for ($r=1; $r -le $Rounds; $r++) {
        $modes = if ($r%2) { 'gpui','egui' } else { 'egui','gpui' }
        foreach ($mode in $modes) {
            $env:DRUMROOM_BENCH_LOG="$benchDir/$mode-$r-$([guid]::NewGuid()).json"
            $arguments=if ($mode -eq 'egui') { '--bench --classic' } else { '--bench' }
            $proc=Start-Process -FilePath $Exe -ArgumentList $arguments -PassThru
            if (!$proc.WaitForExit(45000)) { throw "Benchmark timeout $mode" }
            if ($proc.ExitCode -ne 0) { throw "Benchmark failed $mode" }
            $sample=Get-Content -LiteralPath $env:DRUMROOM_BENCH_LOG -Raw | ConvertFrom-Json
            if ($sample.ui -ne $mode -or $sample.cursor -lt 470000) { throw "Invalid benchmark result" }
            $results+=$sample
            $results | ConvertTo-Json | Set-Content "$benchDir/results.json" -Encoding ascii
            Write-Output "$mode  $($sample.fps) fps  $($sample.working_set_mib) MiB"
        }
    }
} finally {
    $env:DRUMLESS_DATA=$oldData
    $env:DRUMROOM_BENCH_LOG=$oldLog
}
