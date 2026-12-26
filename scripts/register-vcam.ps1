param(
    [string]$DllPath = "$PSScriptRoot\..\target\release\fujicam_dshow.dll"
)

$Resolved = Resolve-Path $DllPath -ErrorAction Stop
Write-Host "Registrazione FujiCam Virtual Camera: $($Resolved.Path)" -ForegroundColor Cyan

$isAdmin = ([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($isAdmin) {
    & regsvr32.exe /s "$($Resolved.Path)"
    if ($LASTEXITCODE -eq 0) {
        Write-Host "FujiCam Virtual Camera registrata con successo!" -ForegroundColor Green
    } else {
        Write-Error "regsvr32 ha restituito codice errore $LASTEXITCODE"
    }
} else {
    Write-Host "Richiesta elevazione UAC per registrare il filtro DirectShow..." -ForegroundColor Yellow
    $proc = Start-Process -FilePath "regsvr32.exe" -ArgumentList "`"$($Resolved.Path)`"" -Verb RunAs -PassThru -Wait
    if ($proc.ExitCode -eq 0) {
        Write-Host "FujiCam Virtual Camera registrata con successo!" -ForegroundColor Green
    } else {
        Write-Error "Registrazione fallita (ExitCode: $($proc.ExitCode))"
    }
}
