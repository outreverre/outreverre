<#
.SYNOPSIS
  Enregistre l'écran de la machine virtuelle d'essai en PNG, vu par Hyper-V, sans rien installer dedans.
#>
param([Parameter(Mandatory)] [string] $Fichier, [string] $Nom = 'Outreverre-Test')
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$espace = 'root\virtualization\v2'
$machine = Get-CimInstance -Namespace $espace -ClassName Msvm_ComputerSystem -Filter "ElementName='$Nom'"
$video = Get-CimAssociatedInstance -InputObject $machine -ResultClassName Msvm_VideoHead | Select-Object -First 1
[int] $l = $video.CurrentHorizontalResolution
[int] $h = $video.CurrentVerticalResolution
$reglages = Get-CimAssociatedInstance -InputObject $machine -ResultClassName Msvm_VirtualSystemSettingData |
    Where-Object VirtualSystemType -eq 'Microsoft:Hyper-V:System:Realized'
$service = Get-CimInstance -Namespace $espace -ClassName Msvm_VirtualSystemManagementService
$r = Invoke-CimMethod -InputObject $service -MethodName GetVirtualSystemThumbnailImage -Arguments @{
    TargetSystem = $reglages; WidthPixels = [uint16] $l; HeightPixels = [uint16] $h
}
if (-not $r.ImageData) { throw "Pas d'image, code $($r.ReturnValue)." }
$image = New-Object Drawing.Bitmap $l, $h, ([Drawing.Imaging.PixelFormat]::Format16bppRgb565)
$zone = New-Object Drawing.Rectangle 0, 0, $l, $h
$bits = $image.LockBits($zone, 'WriteOnly', $image.PixelFormat)
for ($y = 0; $y -lt $h; $y++) {
    [Runtime.InteropServices.Marshal]::Copy($r.ImageData, $y * $l * 2, [IntPtr]($bits.Scan0.ToInt64() + $y * $bits.Stride), $l * 2)
}
$image.UnlockBits($bits)
$image.Save($Fichier, [Drawing.Imaging.ImageFormat]::Png)
$image.Dispose()
"$l x $h"
