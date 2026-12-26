param(
    [string]$DllPath = "$PSScriptRoot\..\target\release\fujicam_dshow.dll"
)

$Resolved = Resolve-Path $DllPath -ErrorAction Stop
Write-Host "Rimozione FujiCam Virtual Camera: $($Resolved.Path)" -ForegroundColor Cyan

$proc = Start-Process -FilePath "regsvr32.exe" -ArgumentList "/u `"$($Resolved.Path)`"" -Verb RunAs -PassThru -Wait
if ($proc.ExitCode -eq 0) {
    Write-Host "FujiCam Virtual Camera rimossa con successo." -ForegroundColor Green
} else {
    Write-Error "Rimozione fallita (ExitCode: $($proc.ExitCode))"
}
