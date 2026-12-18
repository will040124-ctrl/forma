#requires -Version 7.0
# Local Windows package. -Plan checks all non-binary inputs without writing.
# cargo build --release --locked -p forma-hifi --features stream-monet
# pwsh -NoProfile -File tools/cinema65/package-sources.ps1 -Version 0.7.0 -Verbose
# pwsh -NoProfile -File tools/cinema65/package-sources.ps1 -Verbose
[CmdletBinding()]
param(
    [switch]$Plan,
    [ValidateSet('0.7.5', '0.7.6', '0.7.7','0.7.0')] [string]$Version = '0.7.0',
    [ValidatePattern('^[a-zA-Z0-9][a-zA-Z0-9_-]{0,40}$')] [string]$StageName
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$artifacts = (Resolve-Path -LiteralPath (Join-Path $root 'artifacts')).Path
$base = "forma-hifi-v$Version-windows-x64"
$template = Join-Path $artifacts 'forma-hifi-v0.6.6-windows-x64.zip'
# Allow a local revision to be assembled and checked without disturbing the
# running program or the verified archives.
if ($StageName) {
    $target = (Resolve-Path -LiteralPath (Join-Path $root 'target')).Path
    $artifacts = Join-Path $target "stage-$StageName"
    if (!$Plan) {
        [void][IO.Directory]::CreateDirectory($artifacts)
        if ((Get-Item -LiteralPath $artifacts).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "不接受链接  $artifacts"
        }
    }
}
$output = Join-Path $artifacts $base
$templateHash = 'C2C10B3E7A2EA7F752904A2A2D3517013884CF85AF673E0664E6E0566E0C1836'
$utf8 = [Text.UTF8Encoding]::new($false)
$crlf = [string][char]13 + [char]10
$manifest = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
$sources = @{
    'LICENSE' = Join-Path $root 'LICENSE'
    'LICENSE-APACHE' = Join-Path $root 'LICENSE-APACHE'
    'NOTICE.md' = Join-Path $root 'apps/forma-hifi/NOTICE.md'
    'licenses/music-source-licenses.txt' = Join-Path $PSScriptRoot 'music-source-licenses.txt'
}
$player = Join-Path $root 'target/release/forma-hifi.exe'

$guide = [IO.File]::ReadAllText((Join-Path $root "docs/forma-hifi-$Version.md"), $utf8)
$guide = $guide -replace '(?m)^#+ ', ''
$sources.Add('music-sources.md', (Join-Path $root 'docs/music-sources.md'))
if ($Version -in '0.7.6','0.7.7','0.7.0') {
    $sources.Add('试听曲库/Preview-Rain.cmd', (Join-Path $PSScriptRoot 'Preview-Rain.cmd'))
}
if ($Version -in '0.7.7','0.7.0') {
    foreach ($plate in 'meadow','wind','path','flower','parasol','woman') {
        $sources.Add("monet/$plate.png", (Join-Path $root "apps/forma-hifi/resources/monet/$plate.png"))
    }
}
$guideBytes = $utf8.GetBytes(($guide.TrimEnd() -replace '\r?\n', $crlf) + $crlf)

function Assert-OrdinaryFile([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.PSIsContainer -or !$item.Length -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "需要非空的普通文件  $Path"
    }
}

function Assert-Player([string]$Path) {
    Assert-OrdinaryFile $Path
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($Path)
    if ($info.FileVersion -cnotin $Version, "$Version.0" -or
        $info.ProductVersion -cnotin $Version, "$Version.0" -or
        "$($info.FileMajorPart).$($info.FileMinorPart).$($info.FileBuildPart).$($info.FilePrivatePart)" -ne "$Version.0") {
        throw "需要 v$Version，当前文件版本为 $($info.FileVersion)，产品版本为 $($info.ProductVersion)  $Path"
    }
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw "需要 Windows x64 程序  $Path"
        }
    } finally { $reader.Dispose() }
}

# Only carry over the exact public demo media, their launchers and the existing
# licenses. Never enumerate a user's profile, library, cache or plug-in directory.
function Read-PreviewAssets([string]$Destination) {
    Assert-OrdinaryFile $template
    $file = [IO.File]::OpenRead($template)
    try {
        if ((Get-FileHash -InputStream $file -Algorithm SHA256).Hash -cne $templateHash) {
            throw "v0.6.6 试听基准包 SHA-256 不一致  $template"
        }
        $file.Position = 0
        $archive = [IO.Compression.ZipArchive]::new($file, [IO.Compression.ZipArchiveMode]::Read, $true)
        try {
            $count = 0
            foreach ($entry in $archive.Entries) {
                $key = $entry.FullName
                if ($key -cnotmatch '^(licenses/[^/]+|试听曲库/(版本试听/)?[^/]+\.(cmd|flac|ttml))$') { continue }
                $count++
                if ($Destination) {
                    $path = Join-Path $Destination $key
                    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path))
                    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $path, $false)
                } else {
                    $stream = $entry.Open()
                    try { $manifest.Add($key, (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash) }
                    finally { $stream.Dispose() }
                }
            }
            if ($count -ne 50) { throw "v0.6.6 试听与许可清单不完整，找到 $count 项。" }
        } finally { $archive.Dispose() }
    } finally { $file.Dispose() }
}

function Get-ChecksumLine([string]$Archive) {
    $digest = (Get-FileHash -LiteralPath $Archive -Algorithm SHA256).Hash.ToLowerInvariant()
    "$digest  $base.zip$crlf"
}

function Assert-PackageSet([string]$Directory) {
    $folder = Get-Item -LiteralPath $Directory -Force
    if (!$folder.PSIsContainer -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "预览目录异常  $Directory"
    }
    Assert-OrdinaryFile "$Directory.zip"
    Assert-OrdinaryFile "$Directory.zip.sha256"
    Assert-Player (Join-Path $Directory 'forma-hifi.exe')
    $remaining = [Collections.Generic.HashSet[string]]::new($manifest.Keys, [StringComparer]::Ordinal)
    foreach ($item in Get-ChildItem -LiteralPath $Directory -Force -Recurse) {
        $key = [IO.Path]::GetRelativePath($Directory, $item.FullName).Replace('\', '/')
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "不接受链接  $key" }
        if ($item.PSIsContainer) {
            if ($key -cnotin 'licenses', '试听曲库', '试听曲库/版本试听' -and !($Version -in '0.7.7','0.7.0' -and $key -ceq 'monet')) { throw "发现额外目录  $key" }
        } elseif (!$remaining.Remove($key) -or
                  (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash -cne $manifest[$key]) {
            throw "目录与清单不符  $key"
        }
    }
    if ($remaining.Count) { throw "目录缺少  $($remaining -join '、')" }

    $remaining.UnionWith($manifest.Keys)
    $archive = [IO.Compression.ZipFile]::OpenRead("$Directory.zip")
    try {
        foreach ($entry in $archive.Entries) {
            $key = $entry.FullName
            if (!$remaining.Remove($key)) { throw "压缩包内有额外或重复文件  $key" }
            $stream = $entry.Open()
            try { $hash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
            finally { $stream.Dispose() }
            if ($hash -cne $manifest[$key]) { throw "压缩包与清单不符  $key" }
        }
        if ($remaining.Count) { throw "压缩包缺少  $($remaining -join '、')" }
    } finally { $archive.Dispose() }
    $line = Get-ChecksumLine "$Directory.zip"
    if ([IO.File]::ReadAllText("$Directory.zip.sha256") -cne $line) { throw '压缩包 SHA-256 校验失败。' }
    Write-Verbose "已校验目录、压缩包与校验文件，共 $($manifest.Count) 项。"
    $line.TrimEnd()
}

Read-PreviewAssets
foreach ($entry in $sources.GetEnumerator()) {
    Assert-OrdinaryFile $entry.Value
    $manifest.Add($entry.Key, (Get-FileHash -LiteralPath $entry.Value -Algorithm SHA256).Hash)
}
$buffer = [IO.MemoryStream]::new($guideBytes)
try { $manifest.Add('使用说明.txt', (Get-FileHash -InputStream $buffer -Algorithm SHA256).Hash) }
finally { $buffer.Dispose() }
if ($Plan) {
    Write-Output "已核对 $($manifest.Count) 项非程序内容，未检查程序或写入文件。"
    Write-Output "预期程序  $player  v$Version x64"
    Write-Output "预期输出  $output"
    return
}

Assert-Player $player
$sources.Add('forma-hifi.exe', $player)
$manifest.Add('forma-hifi.exe', (Get-FileHash -LiteralPath $player -Algorithm SHA256).Hash)
$existing = @($output, "$output.zip", "$output.zip.sha256" | Where-Object { Test-Path -LiteralPath $_ })
if ($existing.Count) {
    if ($existing.Count -ne 3) { throw "已有输出不完整，已保留原文件  $output" }
    Assert-PackageSet $output
    Write-Output "现有本地包与清单一致，未改动文件  $output"
    return
}

# Stage privately. Never overwrite an existing version or delete another
# process's output, even if a concurrent invocation wins the race.
$work = Join-Path $artifacts ('.stage-' + [Guid]::NewGuid().ToString('N'))
[void](New-Item -Path $work -ItemType Directory)
try {
    $stage = Join-Path $work $base
    [void][IO.Directory]::CreateDirectory($stage)
    Read-PreviewAssets $stage
    foreach ($entry in $sources.GetEnumerator()) {
        $dest = Join-Path $stage $entry.Key
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest))
        [IO.File]::Copy($entry.Value, $dest, $false)
    }
    [IO.File]::WriteAllBytes((Join-Path $stage '使用说明.txt'), $guideBytes)
    [IO.Compression.ZipFile]::CreateFromDirectory(
        $stage, "$stage.zip", [IO.Compression.CompressionLevel]::Optimal, $false, $utf8)
    [IO.File]::WriteAllText("$stage.zip.sha256", (Get-ChecksumLine "$stage.zip"), $utf8)
    $verified = Assert-PackageSet $stage
    if ((Resolve-Path -LiteralPath $stage).Path -cne (Join-Path $work $base) -or
        [IO.Path]::GetDirectoryName($output) -cne $artifacts) { throw '预览输出路径异常。' }
    [IO.Directory]::Move($stage, $output)
    [IO.File]::Move("$stage.zip", "$output.zip")
    [IO.File]::Move("$stage.zip.sha256", "$output.zip.sha256")
    Write-Output $verified
    Write-Output "已完成 $($manifest.Count) 项校验  $output"
} finally {
    $tmp = Get-Item -LiteralPath $work -Force
    if ($tmp.Parent.FullName -ceq $artifacts -and $tmp.FullName -ceq $work -and
        $tmp.Name -cmatch '^\.stage-[0-9a-f]{32}$' -and !($tmp.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $tmp.FullName -Recurse -Force
    }
}
