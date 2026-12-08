param([string]$Exe, [string]$Ico)
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public static class Rec {
  [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode)] public static extern IntPtr BeginUpdateResource(string f, bool del);
  [DllImport("kernel32.dll", SetLastError=true)] public static extern bool UpdateResource(IntPtr h, IntPtr tipo, IntPtr nome, ushort lang, byte[] dados, uint tam);
  [DllImport("kernel32.dll", SetLastError=true)] public static extern bool EndUpdateResource(IntPtr h, bool descarta);
}
"@
$b = [IO.File]::ReadAllBytes($Ico)
$n = [BitConverter]::ToUInt16($b, 4)
$h = [Rec]::BeginUpdateResource($Exe, $false)
if ($h -eq [IntPtr]::Zero) { throw "BeginUpdateResource falhou" }
$grupo = New-Object System.Collections.Generic.List[byte]
$grupo.AddRange([byte[]](0,0,1,0)); $grupo.AddRange([BitConverter]::GetBytes([uint16]$n))
for ($i = 0; $i -lt $n; $i++) {
  $o = 6 + 16 * $i
  $tam = [BitConverter]::ToUInt32($b, $o + 8); $pos = [BitConverter]::ToUInt32($b, $o + 12)
  $dados = New-Object byte[] $tam; [Array]::Copy($b, $pos, $dados, 0, $tam)
  $id = 200 + $i
  if (-not [Rec]::UpdateResource($h, [IntPtr]3, [IntPtr]$id, 1033, $dados, $tam)) { throw "UpdateResource RT_ICON falhou" }
  $grupo.AddRange([byte[]]($b[$o], $b[$o+1], $b[$o+2], 0, 1, 0, 32, 0)); $grupo.AddRange([BitConverter]::GetBytes([uint32]$tam)); $grupo.AddRange([BitConverter]::GetBytes([uint16]$id))
}
$g = $grupo.ToArray()
foreach ($nome in 1, 101) { [void][Rec]::UpdateResource($h, [IntPtr]14, [IntPtr]$nome, 1033, $g, $g.Length) }
if (-not [Rec]::EndUpdateResource($h, $false)) { throw "EndUpdateResource falhou" }
"ok"
