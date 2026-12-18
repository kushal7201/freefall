# Draws Freefall.ico: the orange Drop (BuddyViews.swift, DropShape) in every
# size Windows asks for. Run it only when the shape changes; the file is in git.
#
#   powershell -File clients\windows\app\make-icon.ps1 [-Out FILE]
param([string]$Out = (Join-Path $PSScriptRoot 'Freefall.ico'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function New-Drop([int]$size) {
    # Four times as large, then scaled down: smoother edges than drawing small.
    $big = $size * 4
    $canvas = New-Object System.Drawing.Bitmap $big, $big, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($canvas)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $outline = $size -ge 32
    # The shape spans 3 to 25 of a box of 28; large icons leave room for the white edge.
    $box = if ($outline) { 24.6 } else { 22.8 }
    $k = $big / $box
    $g.ScaleTransform($k, $k)
    $shift = -(14 - $box / 2)
    $g.TranslateTransform($shift, $shift)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddLine(3.0, 3.0, 18.43, 7.34)
    $path.AddArc(7.0, 7.0, 18.0, 18.0, -74.3, 238.6)
    $path.CloseFigure()
    if ($outline) {
        $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::White), 2.2
        $pen.LineJoin = 'Round'
        $g.DrawPath($pen, $path)
    }
    $from = New-Object System.Drawing.PointF 4, 4
    $to = New-Object System.Drawing.PointF 24, 24
    $fill = New-Object System.Drawing.Drawing2D.LinearGradientBrush $from, $to, ([System.Drawing.Color]::FromArgb(0xFF, 0x8F, 0x61)), ([System.Drawing.Color]::FromArgb(0xE3, 0x4A, 0x1C))
    $fill.WrapMode = 'TileFlipXY'
    $g.FillPath($fill, $path)
    if ($size -ge 24) {
        $state = $g.Save()
        $g.TranslateTransform(12.5, 12.5)
        $g.RotateTransform(-45)
        $shine = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(95, 255, 255, 255))
        $g.FillEllipse($shine, -4.5, -3.0, 9.0, 6.0)
        $g.Restore($state)
    }
    $g.Dispose()
    $small = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($small)
    $g.InterpolationMode = 'HighQualityBicubic'
    $g.PixelOffsetMode = 'HighQuality'
    $g.CompositingMode = 'SourceCopy'
    $g.DrawImage($canvas, (New-Object System.Drawing.Rectangle 0, 0, $size, $size))
    $g.Dispose()
    $canvas.Dispose()
    return $small
}

# 48 and below as plain bitmaps (every program reads those), larger as PNG.
function Get-Bitmap([System.Drawing.Bitmap]$b) {
    $n = $b.Width
    $m = New-Object System.IO.MemoryStream
    $w = New-Object System.IO.BinaryWriter $m
    $w.Write([int]40); $w.Write([int]$n); $w.Write([int]($n * 2)); $w.Write([int16]1); $w.Write([int16]32)
    foreach ($i in 1..6) { $w.Write([int]0) }
    for ($y = $n - 1; $y -ge 0; $y--) {
        for ($x = 0; $x -lt $n; $x++) {
            $c = $b.GetPixel($x, $y)
            $w.Write([byte]$c.B); $w.Write([byte]$c.G); $w.Write([byte]$c.R); $w.Write([byte]$c.A)
        }
    }
    $row = [int][Math]::Ceiling($n / 32) * 4
    $w.Write((New-Object byte[] ($row * $n)))
    $w.Flush()
    return , $m.ToArray()
}

$images = @()
foreach ($size in 16, 20, 24, 32, 40, 48, 64, 256) {
    $b = New-Drop $size
    if ($size -le 48) { $bytes = Get-Bitmap $b }
    else {
        $m = New-Object System.IO.MemoryStream
        $b.Save($m, [System.Drawing.Imaging.ImageFormat]::Png)
        $bytes = $m.ToArray()
    }
    $images += , @($size, $bytes)
    $b.Dispose()
}
$file = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $file
$w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]$images.Count)
$at = 6 + 16 * $images.Count
foreach ($i in $images) {
    $size = $i[0] % 256 # 0 means 256
    $w.Write([byte]$size); $w.Write([byte]$size); $w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]32)
    $w.Write([int]$i[1].Length); $w.Write([int]$at)
    $at += $i[1].Length
}
foreach ($i in $images) { $w.Write([byte[]]$i[1]) }
$w.Flush()
[System.IO.File]::WriteAllBytes($Out, $file.ToArray())
"$Out, $($file.Length) bytes"
