# Shared text metrics for the transcription comparison harnesses
# (meeting-ab.ps1, model-language-bench.ps1). Dot-source it:
#   . (Join-Path $PSScriptRoot 'lib\TextMetrics.ps1')

function Get-Words {
    param([string]$Text)
    if (-not $Text) { return @() }
    $clean = $Text.ToLowerInvariant()
    # Keep letters (incl. accented), digits and spaces; punctuation is noise
    # for a word-level comparison.
    $clean = [regex]::Replace($clean, "[^\p{L}\p{Nd}\s]", ' ')
    return @([regex]::Split($clean.Trim(), '\s+') | Where-Object { $_ -ne '' })
}

# Word-level edit distance. Inputs are short cuts (~100 words), so the full
# DP is cheap.
function Get-WordDistance {
    param([string[]]$A, [string[]]$B)
    $n = $A.Count
    $m = $B.Count
    if ($n -eq 0) { return $m }
    if ($m -eq 0) { return $n }
    $prev = New-Object 'int[]' ($m + 1)
    $cur = New-Object 'int[]' ($m + 1)
    for ($j = 0; $j -le $m; $j++) { $prev[$j] = $j }
    for ($i = 1; $i -le $n; $i++) {
        $cur[0] = $i
        for ($j = 1; $j -le $m; $j++) {
            $cost = 1
            if ($A[$i - 1] -eq $B[$j - 1]) { $cost = 0 }
            $del = $prev[$j] + 1
            $ins = $cur[$j - 1] + 1
            $sub = $prev[$j - 1] + $cost
            $best = $del
            if ($ins -lt $best) { $best = $ins }
            if ($sub -lt $best) { $best = $sub }
            $cur[$j] = $best
        }
        [array]::Copy($cur, $prev, $m + 1)
    }
    return $prev[$m]
}

function Format-MarkdownTable {
    param([object[]]$Rows, [string[]]$Columns)
    if (-not $Rows -or $Rows.Count -eq 0) { return "_(sem dados)_`n" }
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.AppendLine('| ' + ($Columns -join ' | ') + ' |')
    [void]$sb.AppendLine('|' + (($Columns | ForEach-Object { '---' }) -join '|') + '|')
    foreach ($r in $Rows) {
        $cells = foreach ($c in $Columns) { ([string]$r.$c) -replace '\|', '\|' -replace "`r?`n", ' ' }
        [void]$sb.AppendLine('| ' + ($cells -join ' | ') + ' |')
    }
    [void]$sb.AppendLine()
    return $sb.ToString()
}

# Runs `--transcribe-file --json` and returns the parsed result object, or
# $null (with a warning) when the binary fails or prints no JSON line.
function Invoke-HeadlessTranscribe {
    param(
        [string]$Exe,
        [string]$File,
        [string]$Model,
        [string]$Language
    )
    $cliArgs = @('--transcribe-file', $File, '--model', $Model, '--json')
    if ($Language) { $cliArgs += @('--language', $Language) }
    # The app logs to stderr. Under a caller's `$ErrorActionPreference =
    # 'Stop'`, Windows PowerShell 5.1 turns any redirected native stderr line
    # into a terminating NativeCommandError, so drop stderr in a scope that
    # does not stop on it.
    $raw = & {
        $ErrorActionPreference = 'Continue'
        & $Exe @cliArgs 2>$null
    }
    if ($LASTEXITCODE -ne 0) {
        Write-Warning "transcribe failed (exit $LASTEXITCODE): $File"
        return $null
    }
    # `--json` prints ONE compact object on its own line; require both braces
    # so a log line that merely opens with '{' cannot be mistaken for it.
    $jsonLine = ($raw | Where-Object {
            $t = $_.Trim(); $t.StartsWith('{') -and $t.EndsWith('}')
        } | Select-Object -Last 1)
    if (-not $jsonLine) {
        Write-Warning "no JSON from: $File"
        return $null
    }
    return $jsonLine | ConvertFrom-Json
}
