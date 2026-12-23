# visual-checks.ps1: the nightly's screenshot comparison (dot-sourced by nightly.ps1 after
# nightly-lib.ps1, whose functions and variables it uses). eq-visual-check draws every scene of
# visual-checks\scenes.json with the night's release client, offline and in a hidden window, and
# compares it with the picture a person approved (docs/visual-checks.md).
#
# It only ever reads the approved pictures: `approve` is a person's step and is never run from here.
# A scene that differs is drawn and compared once more, and reported only when it differs again. The
# pictures show the installation's art, so they stay in this run's folder: visual\changed\review.html
# for the scenes that changed, and nothing once a night has none.

function Add-Visual([string]$text) { $script:Results.visual_lines += $text }

# Draws and compares some scenes (all, with no names) into $folder; the comparison's reports by scene
# name, or a text saying why there is none.
function Compare-Scenes([string]$tool, [string]$exe, $settings, [string[]]$names, [string]$folder, [double]$minutes) {
    $only = @(if ($names.Count) { '--only'; $names -join ',' })
    $what = Split-Path -Leaf $folder
    $drawn = Join-Path $folder 'drawn'
    $capture = Invoke-Limited "visual-$what-capture" (@($tool) + $only + @('capture', '--client', $exe,
        '--eq-dir', (Get-Field $settings 'eq_dir' $Config.eq_dir), '--settings-profile', 'visual-checks/profile', '--out', $drawn)) $Slot $minutes
    if ($capture.late) { return Format-NoAnswer $capture }
    $compare = Invoke-Limited "visual-$what-compare" (@($tool) + $only + @('compare', '--expected', $settings.baselines,
        '--actual', (Join-Path $drawn 'r1'), '--out', $folder)) $Slot 5
    $report = Join-Path $folder 'report.json'
    # It exits 1 when a scene differs, and also when it could not compare: the report tells them apart.
    if ($compare.late -or -not (Test-Path -LiteralPath $report)) { return Format-NoAnswer $(if ($capture.exit -ne 0) { $capture } else { $compare }) }
    Remove-Item -LiteralPath $drawn -Recurse -Force -ErrorAction SilentlyContinue
    $scenes = [ordered]@{}
    foreach ($scene in (Get-Content -LiteralPath $report -Raw -Encoding UTF8 | ConvertFrom-Json)) { $scenes[$scene.scene] = $scene }
    $scenes
}

function Test-Visual([string]$exe) {
    $settings = Get-Field $Config 'visual_checks'
    if (-not (Test-Path -LiteralPath (Join-Path $Slot 'visual-checks\scenes.json'))) {
        Add-Visual 'Screenshots: not checked, this revision has no scene list.'
        return
    }
    $baselines = Get-Field $settings 'baselines'
    if (-not $baselines -or -not @(Get-ChildItem -Path (Join-Path $baselines '*.png') -ErrorAction SilentlyContinue).Count) {
        Add-Visual 'Screenshots: not checked, there are no approved pictures at visual_checks.baselines.'
        return
    }
    $build = Invoke-Limited 'visual-build' @('cargo', $Toolchain, 'build', '--release', '-p', 'eq-visual-check', '--locked') $Slot 10
    if ($build.exit -ne 0) { Add-Visual "Screenshots: not checked, the tool did not build ($(Format-NoAnswer $build))."; return }
    $tool = Join-Path $Target 'release\eq-visual-check.exe'
    $minutes = [double](Get-Field $settings 'limit_minutes' 20)

    $folder = Join-Path $RunDir 'visual'
    Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
    $all = Join-Path $folder 'all'
    $first = Compare-Scenes $tool $exe $settings @() $all $minutes
    if ($first -is [string]) {
        Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
        Add-Visual "Screenshots: not checked, $first."
        return
    }

    $differ = @($first.Keys | Where-Object { $first[$_].status -eq 'fail' -or $first[$_].status -eq 'missing' })
    $second = $null
    if ($differ.Count) {
        $again = Join-Path $folder 'changed'
        $second = Compare-Scenes $tool $exe $settings $differ $again $minutes
        if ($second -is [string]) {
            Remove-Item -LiteralPath $again -Recurse -Force -ErrorAction SilentlyContinue
            Add-Visual "Screenshots: the second look failed, $second; what follows is from the first."
            $second = $null
        }
    }
    $script:Results.visual = @(foreach ($name in $first.Keys) {
        $scene = if ($second -and $differ -ccontains $name -and $second.Contains($name)) { $second[$name] } else { $first[$name] }
        [ordered]@{ scene = $name; status = $scene.status; first = $first[$name].status; note = Get-Field $scene 'note'
            changed_fraction = Get-Field $scene 'changed_fraction'; worst_tile_fraction = Get-Field $scene 'worst_tile_fraction'
            mean_luma_shift = Get-Field $scene 'mean_luma_shift' }
    })
    $by = @{}
    foreach ($status in 'pass', 'fail', 'missing', 'new') { $by[$status] = @($script:Results.visual | Where-Object { $_.status -eq $status }) }

    # Pictures stay only for the scenes that changed.
    $kept = if ($second) { 'changed' } else { 'all' }
    if ($by.fail.Count) {
        if ($second) { Remove-Item -LiteralPath $all -Recurse -Force -ErrorAction SilentlyContinue }
    } else {
        Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
    }

    $line = 'Screenshots: {0} of {1} scenes match their approved pictures' -f $by.pass.Count, $script:Results.visual.Count
    $settled = @($by.pass | Where-Object { $_.first -ne 'pass' } | ForEach-Object { $_.scene })
    if ($settled.Count) { $line += ", $($settled -join ', ') only on a second look" }
    if ($by.new.Count) { $line += "; no approved picture yet: $(@($by.new | ForEach-Object { $_.scene }) -join ', ')" }
    Add-Visual "$line."
    foreach ($scene in $by.fail) { Add-Problem "screenshot $($scene.scene) changed: $($scene.note); see visual\$kept\review.html" }
    if ($by.missing.Count) { Add-Problem "screenshots: the client drew no picture of $(@($by.missing | ForEach-Object { $_.scene }) -join ', ')" }
}
