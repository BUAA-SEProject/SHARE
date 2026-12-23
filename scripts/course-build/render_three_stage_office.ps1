$ErrorActionPreference='Stop'
$projectRoot=Split-Path $PSScriptRoot -Parent
$qa=Join-Path $projectRoot 'tmp/design-readiness/qa'
New-Item -ItemType Directory -Force $qa | Out-Null
$files=Get-Content (Join-Path $projectRoot 'tmp/design-readiness/word-files.json') -Raw -Encoding utf8 | ConvertFrom-Json
$word=New-Object -ComObject Word.Application
$word.Visible=$false
$word.DisplayAlerts=0
try {
 foreach($relative in $files) {
  $file=Get-Item (Join-Path $projectRoot $relative)
  $doc=$word.Documents.Open($file.FullName,$false,$true)
  try {$doc.ExportAsFixedFormat((Join-Path $qa ($file.BaseName+'.pdf')),17);Write-Output $file.BaseName} finally {$doc.Close(0)}
 }
} finally {$word.Quit();[Runtime.InteropServices.Marshal]::ReleaseComObject($word) | Out-Null}
