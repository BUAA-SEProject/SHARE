param([Parameter(Mandatory=$true)][string]$RunDirectory,[string]$SessionId='')
$ErrorActionPreference='Stop'
$projectRoot=Split-Path $PSScriptRoot -Parent
Set-Location $projectRoot
$reviewDirectory=[IO.Path]::GetFullPath((Join-Path $projectRoot $RunDirectory))
if(Test-Path (Join-Path $reviewDirectory 'events.jsonl')) {throw 'Use a new review output directory.'}
$prompt=Get-Content (Join-Path $reviewDirectory 'prompt.txt') -Raw -Encoding utf8
$started=Get-Date
$version=dsh --version
$dshArgs=@('--profile','headless','--patch','./.dsh/review.patch.yml','--json')
if($SessionId) {$dshArgs+=@('--session-id',$SessionId)}
$dshArgs+='-'
$prompt | dsh @dshArgs 1> (Join-Path $reviewDirectory 'events.jsonl') 2> (Join-Path $reviewDirectory 'stderr.log')
$exitCode=$LASTEXITCODE
$events=@(Get-Content (Join-Path $reviewDirectory 'events.jsonl') -Encoding utf8 | Where-Object {$_.Trim()} | ForEach-Object {$_ | ConvertFrom-Json})
$session=$events | Where-Object type -eq session | Select-Object -First 1
$end=$events | Where-Object {$_.type -eq 'status' -and $_.phase -eq 'turn_end'} | Select-Object -Last 1
$final=$events | Where-Object type -eq final | Select-Object -Last 1
@{dshVersion=$version;cwd=$projectRoot;startedAt=$started.ToString('o');finishedAt=(Get-Date).ToString('o');exitCode=$exitCode;sessionId=$session.sessionId;completion=$end.reason.kind} | ConvertTo-Json | Set-Content (Join-Path $reviewDirectory 'run.json') -Encoding utf8
if($exitCode -ne 0 -or !$final -or $end.reason.kind -ne 'completed' -or ((Get-Content (Join-Path $reviewDirectory 'stderr.log') -Raw) -match 'did not activate|unknown preset')) {throw 'Review did not complete successfully; inspect run files.'}
$final.text | Set-Content (Join-Path $reviewDirectory 'answer.md') -Encoding utf8
Write-Output "Completed: $($session.sessionId)"
