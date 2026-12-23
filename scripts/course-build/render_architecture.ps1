$ErrorActionPreference='Stop'
$projectRoot=Split-Path $PSScriptRoot -Parent
$out=Join-Path $projectRoot 'docs/course/deliverables/4-architecture/pdf'
New-Item -ItemType Directory -Force $out | Out-Null
$word=New-Object -ComObject Word.Application
$word.Visible=$false
$word.DisplayAlerts=0
try {
 foreach($file in Get-ChildItem (Join-Path $projectRoot 'docs/course/deliverables/4-architecture/docx') -Filter '*.docx') {
  $doc=$word.Documents.Open($file.FullName,$false,$true)
  try {$doc.ExportAsFixedFormat((Join-Path $out ($file.BaseName+'.pdf')),17)} finally {$doc.Close(0)}
 }
} finally {$word.Quit();[Runtime.InteropServices.Marshal]::ReleaseComObject($word) | Out-Null}
$ppt=New-Object -ComObject PowerPoint.Application
try {
 foreach($file in Get-ChildItem (Join-Path $projectRoot 'docs/course/deliverables/4-architecture/pptx') -Filter '*.pptx') {
  $deck=$ppt.Presentations.Open($file.FullName,$true,$false,$false)
  try {$deck.SaveAs((Join-Path $out ($file.BaseName+'.pdf')),32)} finally {$deck.Close()}
 }
} finally {$ppt.Quit();[Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null}
Write-Output 'Architecture Office exports completed'
