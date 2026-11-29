$ErrorActionPreference = 'Stop'
try {
[Environment]::CurrentDirectory = [Environment]::SystemDirectory
Set-Location -LiteralPath ([Environment]::SystemDirectory)
$source = 'C:\Users\앤기브마케팅\workspace\ai-management\apps\scout-office-dev\r2-admin-update-staff\forest-B57053C5CC26\ScoutForestUpdate.exe'
$pin = 'A7FE3804F42215E237CEF80121E06BCE165DF528E9483A5D7285D06AFA0639AA'
$base = 'C:\Program Files'
foreach ($p in @('C:\',$base)) {
    if ([IO.File]::GetAttributes($p) -band [IO.FileAttributes]::ReparsePoint) { throw 'Linked Program Files path' }
}
$dir = [IO.Path]::Combine($base,'ScoutForestUpdate-'+[Guid]::NewGuid().ToString('N'))
$dest = [IO.Path]::Combine($dir,'ScoutForestUpdate.exe')
$admins = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-544')
$system = [Security.Principal.SecurityIdentifier]::new('S-1-5-18')
$da = [Security.AccessControl.DirectorySecurity]::new()
$fa = [Security.AccessControl.FileSecurity]::new()
foreach ($acl in @($da,$fa)) {
    $acl.SetOwner($admins)
    $acl.SetAccessRuleProtection($true,$false)
    foreach ($sid in @($admins,$system)) {
        $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($sid,'FullControl','Allow'))
    }
}
if ([IO.Directory]::Exists($dir) -or [IO.File]::Exists($dir)) { throw 'Protected staging path collision' }
[void][IO.Directory]::CreateDirectory($dir,$da)
if ([IO.File]::GetAttributes($dir) -band [IO.FileAttributes]::ReparsePoint) { throw 'Linked staging directory' }
$checkAcl = [IO.Directory]::GetAccessControl($dir)
if (!$checkAcl.AreAccessRulesProtected -or $checkAcl.GetOwner([Security.Principal.SecurityIdentifier]).Value -ne $admins.Value) { throw 'Unprotected staging directory' }
$rules = $checkAcl.GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier])
if ($rules.Count -ne 2) { throw 'Unexpected staging directory rules' }
foreach ($r in $rules) {
    if ($r.IdentityReference.Value -notin @($admins.Value,$system.Value) -or $r.AccessControlType -ne 'Allow' -or $r.FileSystemRights -ne 'FullControl') { throw 'Unexpected staging directory access' }
}
$info = [IO.FileInfo]::new($source)
for ($entry=$info; $null -ne $entry;) {
    if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Linked source path' }
    $entry = if ($entry -is [IO.FileInfo]) { $entry.Directory } else { $entry.Parent }
}
$inputFile = [IO.File]::Open($source,'Open','Read','Read')
try {
    $out = [IO.FileStream]::new($dest,'CreateNew',[Security.AccessControl.FileSystemRights]::FullControl,'None',65536,'WriteThrough',$fa)
    try { $inputFile.CopyTo($out); $out.Flush($true) } finally { $out.Dispose() }
} finally { $inputFile.Dispose() }
$verified = [IO.File]::Open($dest,'Open','Read','Read')
$sha = [Security.Cryptography.SHA256]::Create()
try {
    $actual = [BitConverter]::ToString($sha.ComputeHash($verified)).Replace('-','')
    if ($actual -cne $pin) { throw 'Protected executable SHA-256 mismatch' }
    $start = [Diagnostics.ProcessStartInfo]::new($dest,'apply')
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.WorkingDirectory = $dir
    $start.EnvironmentVariables.Clear()
    $start.EnvironmentVariables['SystemRoot'] = 'C:\Windows'
    $start.EnvironmentVariables['WINDIR'] = 'C:\Windows'
    $start.EnvironmentVariables['Path'] = 'C:\Windows\System32'
    $proc = [Diagnostics.Process]::Start($start)
    $proc.WaitForExit()
    $childOut = $proc.StandardOutput.ReadToEnd()
    $childErr = $proc.StandardError.ReadToEnd()
    $childOut | Out-File -LiteralPath (Join-Path $env:TEMP 'scout-office-updater.stdout.log') -Encoding UTF8
    $childErr | Out-File -LiteralPath (Join-Path $env:TEMP 'scout-office-updater.stderr.log') -Encoding UTF8
    if ($proc.ExitCode -ne 0) { throw ('Scout updater returned '+$proc.ExitCode) }
    Write-Output ('APPLIED '+$dir)
} finally { $sha.Dispose(); $verified.Dispose() }
} catch {
    $_ | Out-File -LiteralPath (Join-Path $env:TEMP 'scout-office-apply.error.log') -Encoding UTF8
    exit 1
}
