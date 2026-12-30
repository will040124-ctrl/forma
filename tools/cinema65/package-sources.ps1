#requires -Version 7.0
# Local Windows package. -Plan checks all non-binary inputs without writing.
# cargo build --release --locked -p forma-hifi --features stream-monet
# pwsh -NoProfile -File tools/cinema65/package-sources.ps1 -Version 1.0.3 -PublicRelease -Verbose
# pwsh -NoProfile -File tools/cinema65/package-sources.ps1 -Version 0.7.0 -StageName playback -MainlinePreview -Verbose
[CmdletBinding()]
param(
    [switch]$Plan,
    [switch]$PublicRelease,
    [switch]$MainlinePreview,
    [ValidateSet('0.7.5', '0.7.6', '0.7.7','0.7.0','0.8.0','0.9.2','0.9.3','0.9.4','0.9.7','1.0.0','1.0.1','1.0.2','1.0.3')] [string]$Version = '1.0.3',
    [ValidatePattern('^[a-zA-Z0-9][a-zA-Z0-9_-]{0,40}$')] [string]$StageName
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
if ($PublicRelease -and ($Version -notin '1.0.2','1.0.3' -or $StageName -or $MainlinePreview)) {
    throw '公开版使用 1.0.2 或 1.0.3 的独立输出目录，请勿指定预览选项。'
}
# Keep the exact historical payloads, including the 0.7.0 preview branch.
$stable = $Version -in '1.0.0','1.0.1','1.0.2','1.0.3'
$managementKit = $stable -or $Version -eq '0.9.7'
$themeKit = $managementKit -or $Version -eq '0.9.4'
$inkSamples = $themeKit -or $Version -eq '0.9.3'
$opusKit = $inkSamples -or $Version -eq '0.9.2'
$monetKit = $opusKit -or $Version -in '0.7.7','0.7.0','0.8.0'
$artifacts = Join-Path $root 'artifacts'
if (!$Plan) {
    [void][IO.Directory]::CreateDirectory($artifacts)
    if ((Get-Item -LiteralPath $artifacts).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "不接受链接  $artifacts"
    }
}
$base = if ($Version -in '0.9.4','0.9.7') { "forma-hifi-v$Version-r2-windows-x64" } else { "forma-hifi-v$Version-windows-x64" }
if ($MainlinePreview) {
    if (!$StageName -or $Version -ne '0.7.0') { throw '主线预览需要 -StageName 和当前基础版本 0.7.0。' }
    $base = "forma-hifi-v$Version-preview-$StageName-windows-x64"
}
$template = Join-Path $artifacts 'forma-hifi-v0.6.6-windows-x64.zip'
$templateHash = 'C2C10B3E7A2EA7F752904A2A2D3517013884CF85AF673E0664E6E0566E0C1836'
if (!(Test-Path -LiteralPath $template -PathType Leaf)) {
    # The current delivery contains the same 50 demo and license files.
    $template = Join-Path $artifacts 'forma-hifi-v0.7.0-preview-resume-v08-20261219-windows-x64.zip'
    $templateHash = '701C7F3378E9234BCD1CA10FADBB1CAEB4BD3BB64F8EAE5A6A62BD4BAF35A6D7'
}
# The source bundle carries only the verified sample tracks and notices.
# It can be rebuilt on a clean machine without an older executable.
$portableAssets = Join-Path $PSScriptRoot 'portable-assets.zip'
if ($opusKit -and (Test-Path -LiteralPath $portableAssets -PathType Leaf)) {
    $template = $portableAssets
    $templateHash = 'AC36737DBCC65D3DE970C4487F070F5D4C7F19801D3FAE4CAEA20F8FA49F511C'
}
# Allow a local revision to be assembled and checked without disturbing the
# running program or the verified archives.
if ($StageName) {
    $target = (Resolve-Path -LiteralPath (Join-Path $root 'target')).Path
    $artifacts = Join-Path $target "stage-$StageName"
} elseif ($PublicRelease) {
    $artifacts = Join-Path $artifacts "forma-hifi-$Version-public"
} elseif ($stable) {
    # Each stable version has an independent output directory.
    $artifacts = Join-Path $artifacts "forma-hifi-$Version"
}
if ($StageName -or $stable) {
    if (!$Plan) {
        [void][IO.Directory]::CreateDirectory($artifacts)
        if ((Get-Item -LiteralPath $artifacts).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "不接受链接  $artifacts"
        }
    }
}
$output = Join-Path $artifacts $base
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
if ($MainlinePreview) {
    $preview = [IO.File]::ReadAllText((Join-Path $root 'docs/forma-hifi-preview.md'), $utf8)
    $guide = $preview.TrimEnd() + $crlf + $crlf + $guide
}
$guide = $guide -replace '(?m)^#+ ', ''
if ($opusKit -and !$PublicRelease) {
    $sources.Add('试听曲库/Preview-Doom.cmd', (Join-Path $PSScriptRoot 'Preview-Doom.cmd'))
}
$sources.Add('music-sources.md', (Join-Path $root 'docs/music-sources.md'))
if (!$PublicRelease -and ($monetKit -or $Version -eq '0.7.6')) {
    $sources.Add('试听曲库/Preview-Rain.cmd', (Join-Path $PSScriptRoot 'Preview-Rain.cmd'))
}
if ($monetKit) {
    foreach ($plate in 'meadow','wind','path','flower','parasol','woman') {
        $sources.Add("monet/$plate.png", (Join-Path $root "apps/forma-hifi/resources/monet/$plate.png"))
    }
}
if ($opusKit) {
    foreach ($license in 'libopus-COPYING.txt','symphonia-adapter-libopus-MIT.txt') {
        $sources.Add("licenses/$license", (Join-Path $root "apps/forma-hifi/resources/licenses/$license"))
    }
}
if ($inkSamples) {
    foreach ($license in 'rustybuzz-MIT.txt','tiny-skia-BSD.txt','unicode-segmentation-MIT.txt') {
        $sources.Add("licenses/$license", (Join-Path $root "apps/forma-hifi/resources/licenses/$license"))
    }
    if (!$PublicRelease) {
        foreach ($file in 'Lines.ttml','Preview-Wall.cmd','Preview-Glass.cmd') {
            $sources.Add("主题对照试听/$file", (Join-Path $PSScriptRoot $file))
        }
    }
}
if ($PublicRelease) {
    # Rebuild from the checked-out source alone. No old binary, music library,
    # launcher, or auxiliary preview archive is an input to this release.
    foreach ($font in 'CaveatBrush','GowunDodum','LXGWMarkerGothic','LXGWWenKaiLite','MarckScript',
                      'MaShanZheng','NanumBrushScript','YujiSyuku','ZCOOLQingKeHuangYou','ZCOOLXiaoWei') {
        $sources.Add("licenses/$font-OFL.txt", (Join-Path $root "apps/forma-hifi/resources/fonts/$font-OFL.txt"))
    }
    foreach ($name in 'NOTICE.txt','COPYING.txt','ARPHICPL.TXT') {
        $sources.Add("licenses/$name", (Join-Path $root "vendor/folia-rust/assets/nebbia/$name"))
    }
    foreach ($name in 'chrono-LICENSE.txt','pinyin-LICENSE.txt') {
        $sources.Add("licenses/$name", (Join-Path $root "apps/forma-hifi/resources/licenses/$name"))
    }
    $sources.Add('licenses/ttf-parser-LICENSE-MIT.txt', (Join-Path $PSScriptRoot 'ttf-parser-LICENSE-MIT.txt'))
}
if ($themeKit) {
    # Ship read-only references, never collect the user's active theme directory.
    $sources.Add('主题制作/forma-scenes.md', (Join-Path $root 'docs/forma-scenes.md'))
    $sources.Add('主题制作/atrium.json', (Join-Path $root 'tools/forma-scenes/themes/atrium.json'))
    $sources.Add('主题制作/forma-scene.schema.json', (Join-Path $root 'tools/forma-scenes/forma-scene.schema.json'))
}
if ($managementKit) {
    $sources.Add('主题制作/tide.json', (Join-Path $root 'tools/forma-scenes/themes/tide.json'))
    foreach ($doc in 'forma-map-0.9.6.md','forma-management-0.9.7.md','forma-languages.md') {
        $sources.Add($doc, (Join-Path $root "docs/$doc"))
    }
}
if ($stable) {
    foreach ($locale in 'en','ja','de') {
        $sources.Add("Guide.$locale.txt", (Join-Path $root "docs/forma-hifi-$Version.$locale.txt"))
    }
    # Use the default Windows text viewer for notices without a Markdown app.
    $sources.Add('NOTICE.txt', (Join-Path $root 'apps/forma-hifi/NOTICE.md'))
    # The v1 examples resolve ../theme.schema.json from their child folder.
    $sources.Add('theme.schema.json', (Join-Path $root 'tools/forma-scenes/theme.schema.json'))
    $sources.Add('主题制作/starter.json', (Join-Path $root 'tools/forma-scenes/themes/starter.json'))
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
    # Only the R2 builds and the original stable 1.0.0 used file revision 1.
    $fileVersion = if ($Version -in '0.9.4','0.9.7','1.0.0') { "$Version.1" } else { "$Version.0" }
    if (($Version -in '1.0.1','1.0.2','1.0.3' -and ($info.FileVersion -cne $fileVersion -or $info.ProductVersion -cne $Version -or
            "$($info.ProductMajorPart).$($info.ProductMinorPart).$($info.ProductBuildPart).$($info.ProductPrivatePart)" -ne "$Version.0")) -or
        $info.FileVersion -cnotin $Version, $fileVersion -or
        $info.ProductVersion -cnotin $Version, "$Version.0" -or
        "$($info.FileMajorPart).$($info.FileMinorPart).$($info.FileBuildPart).$($info.FilePrivatePart)" -ne $fileVersion) {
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
            throw "试听基准包 SHA-256 不一致  $template"
        }
        $file.Position = 0
        $archive = [IO.Compression.ZipArchive]::new($file, [IO.Compression.ZipArchiveMode]::Read, $true)
        try {
            $count = 0
            foreach ($entry in $archive.Entries) {
                $key = $entry.FullName
                # Always use the current source tree for these versioned inputs.
                if ($key -cin 'licenses/music-source-licenses.txt', '试听曲库/Preview-Rain.cmd') { continue }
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
            if ($count -ne 50) { throw "试听与许可清单不完整，找到 $count 项。" }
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
            if ($PublicRelease -and $key -cnotin 'licenses', 'monet', '主题制作') { throw "公开包中的未知目录  $key" }
            if ($inkSamples -and $key -ceq '主题对照试听') { continue }
            if ($themeKit -and $key -ceq '主题制作') { continue }
            if ($key -cnotin 'licenses', '试听曲库', '试听曲库/版本试听' -and !($monetKit -and $key -ceq 'monet')) { throw "发现额外目录  $key" }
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

if (!$PublicRelease) { Read-PreviewAssets }
if ($inkSamples -and !$PublicRelease) {
    # Reuse the exact bundled recording. Keep it outside the indexed demo library.
    $manifest.Add('主题对照试听/Lines.flac', $manifest['试听曲库/FaultLine.flac'])
}
foreach ($entry in $sources.GetEnumerator()) {
    Assert-OrdinaryFile $entry.Value
    $manifest.Add($entry.Key, (Get-FileHash -LiteralPath $entry.Value -Algorithm SHA256).Hash)
}
$buffer = [IO.MemoryStream]::new($guideBytes)
try { $manifest.Add('使用说明.txt', (Get-FileHash -InputStream $buffer -Algorithm SHA256).Hash) }
finally { $buffer.Dispose() }
$expected = if ($PublicRelease) { 46 } else { 86 }
if ($stable -and $manifest.Count -ne $expected) { throw "发布包应含 $expected 项非程序文件，当前有 $($manifest.Count) 项。" }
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
    if (!$PublicRelease) { Read-PreviewAssets $stage }
    foreach ($entry in $sources.GetEnumerator()) {
        $dest = Join-Path $stage $entry.Key
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest))
        [IO.File]::Copy($entry.Value, $dest, $false)
    }
    if ($inkSamples -and !$PublicRelease) {
        [IO.File]::Copy((Join-Path $stage '试听曲库/FaultLine.flac'), (Join-Path $stage '主题对照试听/Lines.flac'), $false)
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
