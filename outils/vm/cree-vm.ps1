<#
.SYNOPSIS
  Crée la machine virtuelle d'essai d'Outreverre et y installe Windows sans question.
.DESCRIPTION
  Demande l'appartenance au groupe « Administrateurs Hyper-V », pas les droits administrateur.
  La machine n'a pas de réseau. Le mot de passe du compte « essai » est tiré au hasard et rangé dans
  le dossier de la machine, jamais dans le dépôt.
#>
param(
    [Parameter(Mandatory)] [string] $Iso,
    [Parameter(Mandatory)] [string] $Dossier,
    [string] $Nom = 'Outreverre-Test'
)
$ErrorActionPreference = 'Stop'
if (Get-VM -Name $Nom -ErrorAction SilentlyContinue) { throw "La machine $Nom existe déjà." }
New-Item -ItemType Directory -Force $Dossier | Out-Null

# Mot de passe d'essai.
$octets = New-Object byte[] 18
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($octets)
$motDePasse = 'Aa1' + ([Convert]::ToBase64String($octets) -replace '[+/=]', 'x')
[IO.File]::WriteAllText("$Dossier\mot-de-passe.txt", $motDePasse)

# Disque de réponses : une petite image ISO faite avec IMAPI, fourni par Windows.
$source = "$Dossier\reponses"
New-Item -ItemType Directory -Force $source | Out-Null
$xml = [IO.File]::ReadAllText("$PSScriptRoot\autounattend.xml").Replace('@MOT_DE_PASSE@', $motDePasse)
[IO.File]::WriteAllText("$source\autounattend.xml", $xml, (New-Object Text.UTF8Encoding $false))
Add-Type -TypeDefinition @'
using System; using System.IO; using System.Runtime.InteropServices; using System.Runtime.InteropServices.ComTypes;
public static class Flux {
    public static void Ecrit(object source, string chemin) {
        var flux = (IStream)source; var tampon = new byte[65536]; IntPtr lu = Marshal.AllocHGlobal(4);
        using (var f = File.Create(chemin)) {
            while (true) { flux.Read(tampon, tampon.Length, lu); int n = Marshal.ReadInt32(lu); if (n == 0) break; f.Write(tampon, 0, n); }
        }
        Marshal.FreeHGlobal(lu);
    }
}
'@
$image = New-Object -ComObject IMAPI2FS.MsftFileSystemImage
$image.FileSystemsToCreate = 3   # ISO 9660 et Joliet
$image.VolumeName = 'REPONSES'
$image.Root.AddTree($source, $false)
[Flux]::Ecrit($image.CreateResultImage().ImageStream, "$Dossier\reponses.iso")
Remove-Item -Recurse -Force $source -Confirm:$false

New-VM -Name $Nom -Generation 2 -MemoryStartupBytes 8GB -Path $Dossier -NewVHDPath "$Dossier\$Nom.vhdx" -NewVHDSizeBytes 80GB | Out-Null
Get-VMNetworkAdapter -VMName $Nom | Remove-VMNetworkAdapter
Set-VM -Name $Nom -ProcessorCount 4 -StaticMemory -CheckpointType Standard -AutomaticCheckpointsEnabled $false -AutomaticStartAction Nothing -AutomaticStopAction ShutDown
Set-VMKeyProtector -VMName $Nom -NewLocalKeyProtector
Enable-VMTPM -VMName $Nom
$dvd = Add-VMDvdDrive -VMName $Nom -Path $Iso -Passthru
Add-VMDvdDrive -VMName $Nom -Path "$Dossier\reponses.iso"
Set-VMFirmware -VMName $Nom -EnableSecureBoot On -SecureBootTemplate MicrosoftWindows -FirstBootDevice $dvd
Start-VM -Name $Nom

# « Appuyez sur une touche pour démarrer du CD » : on appuie à la place de l'utilisateur.
$machine = Get-CimInstance -Namespace root\virtualization\v2 -ClassName Msvm_ComputerSystem -Filter "ElementName='$Nom'"
$clavier = Get-CimAssociatedInstance -InputObject $machine -ResultClassName Msvm_Keyboard
foreach ($i in 1..15) {
    Invoke-CimMethod -InputObject $clavier -MethodName TypeKey -Arguments @{ keyCode = [uint32]0x20 } | Out-Null
    Start-Sleep -Milliseconds 700
}
"Installation lancée dans $Nom."
