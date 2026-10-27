$ErrorActionPreference='Stop'
$analysisRoot=Split-Path $PSScriptRoot -Parent
$analysisBase=Join-Path $analysisRoot 'docs/deliverables/docx/requirements-analysis'
$analysisQa=Join-Path $analysisRoot 'tmp/analysis/qa'
New-Item -ItemType Directory -Force $analysisQa | Out-Null
$word=New-Object -ComObject Word.Application
$word.Visible=$false
$word.DisplayAlerts=0
try {
 foreach($file in Get-ChildItem $analysisBase -Filter '*.docx') {
  $doc=$word.Documents.Open($file.FullName,$false,$true)
  try {$doc.ExportAsFixedFormat((Join-Path $analysisQa ($file.BaseName+'.pdf')),17)} finally {$doc.Close(0)}
 }
} finally {$word.Quit(); [Runtime.InteropServices.Marshal]::ReleaseComObject($word) | Out-Null}
$powerpoint=New-Object -ComObject PowerPoint.Application
try {
 $slideBase=Join-Path $analysisRoot 'docs/deliverables/pptx/requirements-analysis'
 foreach($file in Get-ChildItem $slideBase -Filter '*.pptx') {
  $pres=$powerpoint.Presentations.Open($file.FullName,$true,$false,$false)
  try {
   $pres.SaveAs((Join-Path $analysisQa ($file.BaseName+'.pdf')),32)
   $pres.Export((Join-Path $analysisQa 'slides'),'PNG',1920,1080)
  } finally {$pres.Close()}
 }
} finally {$powerpoint.Quit(); [Runtime.InteropServices.Marshal]::ReleaseComObject($powerpoint) | Out-Null}
Write-Output 'Office PDF and slide rendering complete'
