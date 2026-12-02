#Requires -Version 5.1
<#
.SYNOPSIS
    Gera assets/icon.ico (tile escuro + check azul/branco) para o executável.

.EXAMPLE
    ./scripts/make-icon.ps1
#>
param(
    [string]$OutFile = (Join-Path (Split-Path -Parent $PSScriptRoot) 'assets\icon.ico')
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function Add-RoundedRect {
    param($Path, [single]$X, [single]$Y, [single]$W, [single]$H, [single]$R)
    $d = $R * 2
    $Path.AddArc($X, $Y, $d, $d, 180, 90)
    $Path.AddArc($X + $W - $d, $Y, $d, $d, 270, 90)
    $Path.AddArc($X + $W - $d, $Y + $H - $d, $d, $d, 0, 90)
    $Path.AddArc($X, $Y + $H - $d, $d, $d, 90, 90)
    $Path.CloseFigure()
}

function New-IconBitmap {
    param([int]$Size)

    $bmp = New-Object System.Drawing.Bitmap($Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $s = [single]$Size
    $inset = [single]($Size * 0.03)
    $radius = [single]($Size * 0.22)

    $tile = New-Object System.Drawing.Drawing2D.GraphicsPath
    Add-RoundedRect $tile $inset $inset ($s - 2 * $inset) ($s - 2 * $inset) $radius
    $bgBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 11, 18, 32))
    $g.FillPath($bgBrush, $tile)

    $borderPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 10, 102, 194), [single][math]::Max(1.0, $Size * 0.035))
    $g.DrawPath($borderPen, $tile)

    $checkPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 226, 232, 240), [single][math]::Max(1.6, $Size * 0.105))
    $checkPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $checkPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $checkPen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    $points = @(
        (New-Object System.Drawing.PointF([single]($Size * 0.28), [single]($Size * 0.52))),
        (New-Object System.Drawing.PointF([single]($Size * 0.44), [single]($Size * 0.68))),
        (New-Object System.Drawing.PointF([single]($Size * 0.74), [single]($Size * 0.34)))
    )
    $g.DrawLines($checkPen, $points)

    $bgBrush.Dispose()
    $borderPen.Dispose()
    $checkPen.Dispose()
    $tile.Dispose()
    $g.Dispose()

    return $bmp
}

$sizes = @(16, 24, 32, 48, 64, 128, 256)
$images = @()

foreach ($size in $sizes) {
    $bmp = New-IconBitmap -Size $size
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    $images += [pscustomobject]@{ Size = $size; Bytes = $ms.ToArray() }
    $ms.Dispose()
}

$dir = Split-Path -Parent $OutFile
if ($dir -and -not (Test-Path $dir)) {
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
}

$stream = New-Object System.IO.MemoryStream
$writer = New-Object System.IO.BinaryWriter($stream)
$writer.Write([UInt16]0)
$writer.Write([UInt16]1)
$writer.Write([UInt16]$images.Count)

$offset = 6 + (16 * $images.Count)
foreach ($img in $images) {
    $dim = if ($img.Size -ge 256) { 0 } else { $img.Size }
    $writer.Write([Byte]$dim)
    $writer.Write([Byte]$dim)
    $writer.Write([Byte]0)
    $writer.Write([Byte]0)
    $writer.Write([UInt16]1)
    $writer.Write([UInt16]32)
    $writer.Write([UInt32]$img.Bytes.Length)
    $writer.Write([UInt32]$offset)
    $offset += $img.Bytes.Length
}
foreach ($img in $images) {
    $writer.Write($img.Bytes)
}
$writer.Flush()
[System.IO.File]::WriteAllBytes($OutFile, $stream.ToArray())
$writer.Dispose()
$stream.Dispose()

Write-Host "Ícone criado: $OutFile"
