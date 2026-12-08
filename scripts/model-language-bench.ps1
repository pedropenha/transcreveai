<#
.SYNOPSIS
  Compares transcription models on the user's own Portuguese audio: how often
  each one drifts into English, how fast it is, and (when reference
  transcripts exist) its word error rate.

.DESCRIPTION
  Decides the default pt-BR model (see the language-lock work). Each "run" is
  a model id plus the language intent passed with `--language`, so a model
  that only auto-detects (Parakeet TDT v3) is compared against models forced
  to Portuguese (Nemotron 3.5 with `pt-BR`, Canary 1B v2 with `pt`) without
  touching the app's persisted settings.

  Samples:
    - every 16 kHz mono WAV under -Recordings (the app's dictation
      recordings: short utterances, where English drift shows up most);
    - optionally the -Variant (default `exact`) cuts of a meeting, from the manifest written by
      the `meeting::live::ab_variants` test (see meeting-ab.ps1).

  Metrics per run:
    LeakPct      share of non-empty samples with at least one English
                 function word (but, the, in...) inside the text: catches
                 mid-sentence drift that whole-text language ID misses;
    EnWords      total such words;
    EnglishPct   share of non-empty samples whose output was identified as
                 English by the app's own strict text language ID;
    OtherPct     identified as some language other than Portuguese/English;
    UnsurePct    the language ID declined to decide (short/ambiguous text);
    WER          word error rate against references\<sample>.txt, when present;
    RTFx         seconds of audio per second of processing.
  Text is never sent anywhere; everything stays in -Out.

.EXAMPLE
  . .\scripts\windows-dev-env.ps1 -BypassJunction
  .\scripts\model-language-bench.ps1 -Out D:\bench
  # optional: meeting cuts too
  .\scripts\model-language-bench.ps1 -Out D:\bench -Manifest D:\ab\manifest.json -MaxCuts 60
#>
[CmdletBinding()]
param(
    # "model-id=language" pairs; language is `auto` or a code (pt, pt-BR, en).
    [string[]]$Runs = @(
        'handy-computer/parakeet-tdt-0.6b-v3-gguf/parakeet-tdt-0.6b-v3-Q8_0.gguf=auto',
        'handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf=pt-BR',
        'handy-computer/canary-1b-v2-gguf/canary-1b-v2-Q5_K_M.gguf=pt'
    ),

    # Folder of dictation WAVs (default: the app's recordings folder).
    [string]$Recordings = (Join-Path $env:APPDATA 'br.com.creator4all.transcreve.ai\recordings'),

    # Optional meeting-cuts manifest (meeting::live::ab_variants output).
    [string]$Manifest,

    # Which manifest variant to use: `exact` (today's cut, flush to the VAD)
    # or `padded` (+pre-roll/tail, as dictation does).
    [ValidateSet('exact', 'padded', 'whole')]
    [string]$Variant = 'exact',

    # Stop after this many meeting cuts (0 = all).
    [int]$MaxCuts = 0,

    # Output folder for results.json / report.md; put hand-corrected
    # transcripts in <Out>\references\<sample-name>.txt to get WER.
    [Parameter(Mandatory = $true)]
    [string]$Out,

    # App binary. Must be a DEBUG build: release has no stdout on Windows.
    [string]$Exe = "D:\t\debug\transcreve-ai.exe",

    # Re-transcribe samples already in results.json.
    [switch]$Fresh
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib\TextMetrics.ps1')

if (-not (Test-Path $Exe)) { throw "app binary not found: $Exe" }
if (-not (Test-Path $Out)) { New-Item -ItemType Directory -Path $Out | Out-Null }
$referencesDir = Join-Path $Out 'references'
if (-not (Test-Path $referencesDir)) { New-Item -ItemType Directory -Path $referencesDir | Out-Null }
$resultsPath = Join-Path $Out 'results.json'
$reportPath = Join-Path $Out 'report.md'

# ------------------------------------------------------------------ runs ----

function ConvertTo-Run {
    param([string]$Spec)
    $at = $Spec.LastIndexOf('=')
    if ($at -le 0 -or $at -eq $Spec.Length - 1) { throw "bad -Runs entry (want model=language): $Spec" }
    $model = $Spec.Substring(0, $at)
    $language = $Spec.Substring($at + 1)
    return [pscustomobject]@{
        Model    = $model
        Language = $language
        Label    = "$(($model -split '/')[-1] -replace '\.gguf$', '') [$language]"
    }
}
$runList = @($Runs | ForEach-Object { ConvertTo-Run $_ })

# --------------------------------------------------------------- samples ----

$samples = @()
if (Test-Path $Recordings) {
    foreach ($wav in Get-ChildItem -Path $Recordings -Filter '*.wav' | Sort-Object Name) {
        $samples += [pscustomobject]@{ Name = $wav.BaseName; File = $wav.FullName; Kind = 'dictation' }
    }
}
if ($Manifest) {
    if (-not (Test-Path $Manifest)) { throw "manifest not found: $Manifest" }
    $cuts = (Get-Content $Manifest -Raw -Encoding UTF8 | ConvertFrom-Json).cuts |
        Where-Object { $_.variant -eq $Variant } | Sort-Object track, block, index
    if ($MaxCuts -gt 0) { $cuts = $cuts | Select-Object -First $MaxCuts }
    foreach ($c in $cuts) {
        $samples += [pscustomobject]@{
            Name = "meeting-$($c.track)-b$($c.block)-c$($c.index)"
            File = $c.file
            Kind = 'meeting'
        }
    }
}
if ($samples.Count -eq 0) { throw "no samples found (check -Recordings / -Manifest)" }
Write-Host "$($samples.Count) sample(s) x $($runList.Count) run(s)" -ForegroundColor Cyan

# --------------------------------------------------------------- results ----

$results = @{}
if ((Test-Path $resultsPath) -and (-not $Fresh)) {
    foreach ($r in (Get-Content $resultsPath -Raw -Encoding UTF8 | ConvertFrom-Json)) {
        $results["$($r.label)|$($r.file)"] = $r
    }
    Write-Host "Reusing $($results.Count) cached result(s)" -ForegroundColor DarkGray
}

function Save-Results {
    $results.Values | Sort-Object label, kind, sample |
        ConvertTo-Json -Depth 5 | Out-File -FilePath $resultsPath -Encoding utf8
}

$total = $samples.Count * $runList.Count
$done = 0
foreach ($run in $runList) {
    foreach ($s in $samples) {
        $done++
        $key = "$($run.Label)|$($s.File)"
        if ($results.ContainsKey($key)) { continue }
        if (-not (Test-Path $s.File)) { Write-Warning "missing sample: $($s.File)"; continue }
        Write-Progress -Activity 'model-language-bench' -Status "$($run.Label) / $($s.Name)" `
            -PercentComplete ([math]::Min(100, 100.0 * $done / $total))

        $parsed = Invoke-HeadlessTranscribe -Exe $Exe -File $s.File -Model $run.Model -Language $run.Language
        if (-not $parsed) { continue }
        $results[$key] = [pscustomobject]@{
            label           = $run.Label
            model           = $run.Model
            language        = $run.Language
            sample          = $s.Name
            kind            = $s.Kind
            file            = $s.File
            audio_secs      = $parsed.audio_secs
            best_ms         = $parsed.best_ms
            output_language = $parsed.output_language
            text            = $parsed.text
        }
        if ($done % 10 -eq 0) { Save-Results }
    }
}
Write-Progress -Activity 'model-language-bench' -Completed
Save-Results
Write-Host "results -> $resultsPath" -ForegroundColor Green

# --------------------------------------------------------------- metrics ----

function Get-Reference {
    param([string]$Sample)
    $path = Join-Path $referencesDir "$Sample.txt"
    if (Test-Path $path) { return (Get-Content $path -Raw -Encoding UTF8) }
    return $null
}

# Whole-text language ID misses English that leaks INTO a Portuguese
# sentence ("But ten in mente"). Count English function words that are not
# also Portuguese words (no "a", "e", "do", "no", "me", "se"...): proper
# nouns and tech loanwords (Slack, task, dashboard) are never on the list.
$EnglishFunctionWords = [System.Collections.Generic.HashSet[string]]::new([string[]]@(
    'the', 'but', 'and', 'with', 'is', 'are', 'was', 'were', 'this', 'that', 'these',
    'those', 'of', 'to', 'in', 'on', 'at', 'it', 'its', 'you', 'your', 'we', 'they',
    'he', 'she', 'have', 'has', 'had', 'what', 'which', 'who', 'so', 'because', 'just',
    'not', 'be', 'been', 'will', 'would', 'can', 'could', 'should', 'there', 'their',
    'from', 'about', 'if', 'then', 'than', 'also', 'very', 'my', 'our', 'i', 'an', 'or'
))

function Get-EnglishWordCount {
    param([string]$Text)
    return @(Get-Words -Text $Text | Where-Object { $EnglishFunctionWords.Contains($_) }).Count
}

function Get-Pct {
    param([int]$Part, [int]$Whole)
    if ($Whole -le 0) { return 0 }
    return [math]::Round(100.0 * $Part / $Whole, 1)
}

$rows = @($results.Values)
$summary = foreach ($run in $runList) {
    foreach ($kind in @('dictation', 'meeting')) {
        $set = @($rows | Where-Object { $_.label -eq $run.Label -and $_.kind -eq $kind })
        if ($set.Count -eq 0) { continue }
        $spoken = @($set | Where-Object { $_.text -and $_.text.Trim() -ne '' })
        $english = @($spoken | Where-Object { $_.output_language -eq 'en' }).Count
        $other = @($spoken | Where-Object { $_.output_language -and $_.output_language -notin @('pt', 'en') }).Count
        $unsure = @($spoken | Where-Object { -not $_.output_language }).Count
        $leaky = @($spoken | Where-Object { (Get-EnglishWordCount -Text $_.text) -gt 0 }).Count
        $enWords = 0
        foreach ($r in $spoken) { $enWords += Get-EnglishWordCount -Text $r.text }
        $errors = 0; $refWords = 0; $withRef = 0
        foreach ($r in $set) {
            $ref = Get-Reference -Sample $r.sample
            if ($null -eq $ref) { continue }
            $withRef++
            $refList = Get-Words -Text $ref
            $errors += Get-WordDistance -A $refList -B (Get-Words -Text $r.text)
            $refWords += $refList.Count
        }
        $audio = ($set | Measure-Object -Property audio_secs -Sum).Sum
        $ms = ($set | Measure-Object -Property best_ms -Sum).Sum
        [pscustomobject]@{
            Run        = $run.Label
            Kind       = $kind
            Samples    = $set.Count
            Empty      = $set.Count - $spoken.Count
            EnglishPct = Get-Pct $english $spoken.Count
            OtherPct   = Get-Pct $other $spoken.Count
            UnsurePct  = Get-Pct $unsure $spoken.Count
            LeakPct    = Get-Pct $leaky $spoken.Count
            EnWords    = $enWords
            WER      = $(if ($refWords -gt 0) { "$(Get-Pct $errors $refWords)% ($withRef ref)" } else { '-' })
            RTFx       = $(if ($ms -gt 0) { [math]::Round($audio / ($ms / 1000.0), 1) } else { 0 })
        }
    }
}

# Pairwise word divergence between runs (no reference needed): high
# divergence on a sample is where a human should listen.
$pairs = @()
for ($i = 0; $i -lt $runList.Count; $i++) {
    for ($j = $i + 1; $j -lt $runList.Count; $j++) {
        $a = $runList[$i]; $b = $runList[$j]
        $dist = 0; $words = 0
        foreach ($s in $samples) {
            $ra = $results["$($a.Label)|$($s.File)"]; $rb = $results["$($b.Label)|$($s.File)"]
            if (-not $ra -or -not $rb) { continue }
            $wb = Get-Words -Text $rb.text
            $dist += Get-WordDistance -A (Get-Words -Text $ra.text) -B $wb
            $words += $wb.Count
        }
        $pairs += [pscustomobject]@{ A = $a.Label; B = $b.Label; DivergencePct = Get-Pct $dist $words }
    }
}

# ---------------------------------------------------------------- report ----

$md = New-Object System.Text.StringBuilder
[void]$md.AppendLine('# Teste de modelos em portugues')
[void]$md.AppendLine()
[void]$md.AppendLine("- Gerado: $(Get-Date -Format 'yyyy-MM-dd HH:mm') - binario ``$Exe``")
[void]$md.AppendLine("- Amostras: $(@($samples | Where-Object Kind -eq 'dictation').Count) de ditado, $(@($samples | Where-Object Kind -eq 'meeting').Count) cortes de reuniao")
[void]$md.AppendLine()
[void]$md.AppendLine('## Resumo')
[void]$md.AppendLine()
[void]$md.Append((Format-MarkdownTable -Rows $summary -Columns @(
    'Run', 'Kind', 'Samples', 'Empty', 'LeakPct', 'EnWords', 'EnglishPct', 'OtherPct', 'UnsurePct', 'WER', 'RTFx')))
[void]$md.AppendLine('`LeakPct` e o numero que decide: amostras com pelo menos uma palavra funcional')
[void]$md.AppendLine('inglesa (but, the, in, with...) no meio do texto; `EnWords` = total delas.')
[void]$md.AppendLine('`EnglishPct` = texto inteiro identificado como ingles (conservador; `UnsurePct`')
[void]$md.AppendLine('= nao decidiu). `WER` so aparece com `references\<amostra>.txt`.')
[void]$md.AppendLine()
[void]$md.AppendLine('## Divergencia entre modelos')
[void]$md.AppendLine()
[void]$md.Append((Format-MarkdownTable -Rows $pairs -Columns @('A', 'B', 'DivergencePct')))
[void]$md.AppendLine('## Lado a lado')
[void]$md.AppendLine()
foreach ($s in $samples) {
    [void]$md.AppendLine("### $($s.Name) ($($s.Kind))")
    [void]$md.AppendLine()
    $side = foreach ($run in $runList) {
        $r = $results["$($run.Label)|$($s.File)"]
        if (-not $r) { continue }
        $leaked = @(Get-Words -Text $r.text | Where-Object { $EnglishFunctionWords.Contains($_) })
        $flag = $(if ($r.output_language -eq 'en') { 'INGLES' } elseif ($r.output_language) { $r.output_language } else { '?' })
        if ($leaked.Count -gt 0) { $flag = "$flag + EN: $($leaked -join ', ')" }
        [pscustomobject]@{ Run = $run.Label; Idioma = $flag; Texto = $r.text }
    }
    [void]$md.Append((Format-MarkdownTable -Rows @($side) -Columns @('Run', 'Idioma', 'Texto')))
}
$md.ToString() | Out-File -FilePath $reportPath -Encoding utf8
Write-Host "report  -> $reportPath" -ForegroundColor Green
$summary | Format-Table Run, Kind, Samples, Empty, LeakPct, EnWords, EnglishPct, OtherPct, UnsurePct, WER, RTFx
