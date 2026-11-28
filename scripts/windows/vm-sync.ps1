# Runs in the Windows virtual machine after scripts/windows/vm.sh has
# unpacked the Mac's tree into C:\src\Sail: takes away the files that are no
# longer on the Mac (the list is .vm-files), then the folders left empty.
# The build folder, target, is never touched.
$ErrorActionPreference = 'Stop'
$root = 'C:\src\Sail'
$list = Join-Path $root '.vm-files'

$keep = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::OrdinalIgnoreCase)
foreach ($line in Get-Content $list) {
    if ($line) { [void]$keep.Add($line.Replace('/', '\')) }
}
[void]$keep.Add('.vm-files')

$target = Join-Path $root 'target'
Get-ChildItem $root -Recurse -File -Force |
    Where-Object { -not $_.FullName.StartsWith("$target\", [System.StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object {
        $relative = $_.FullName.Substring($root.Length + 1)
        if (-not $keep.Contains($relative)) { Remove-Item -LiteralPath $_.FullName -Force }
    }

Get-ChildItem $root -Recurse -Directory -Force |
    Where-Object { $_.FullName -ne $target -and -not $_.FullName.StartsWith("$target\", [System.StringComparison]::OrdinalIgnoreCase) } |
    Sort-Object { $_.FullName.Length } -Descending |
    Where-Object { -not (Get-ChildItem -LiteralPath $_.FullName -Force) } |
    ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force }
