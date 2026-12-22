# Generates the Snapback app icons (PNG set + multi-size ICO) into
# apps/desktop/src-tauri/icons using System.Drawing (Windows PowerShell 5.1+).
param(
    [string]$OutDir = (Join-Path $PSScriptRoot '..\apps\desktop\src-tauri\icons')
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

function New-SnapbackBitmap {
    param([int]$Size)

    $bmp = New-Object System.Drawing.Bitmap($Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $s = [float]$Size / 100.0

    # Rounded dark tile.
    $pad = 4.0 * $s
    $radius = 24.0 * $s
    $rect = New-Object System.Drawing.RectangleF($pad, $pad, (100.0 * $s - 2 * $pad), (100.0 * $s - 2 * $pad))
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2.0 * $radius
    $path.AddArc($rect.X, $rect.Y, $d, $d, 180, 90)
    $path.AddArc($rect.Right - $d, $rect.Y, $d, $d, 270, 90)
    $path.AddArc($rect.Right - $d, $rect.Bottom - $d, $d, $d, 0, 90)
    $path.AddArc($rect.X, $rect.Bottom - $d, $d, $d, 90, 90)
    $path.CloseFigure()

    $tileBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($rect, [System.Drawing.Color]::FromArgb(255, 22, 34, 32), [System.Drawing.Color]::FromArgb(255, 10, 16, 16), 55.0)
    $g.FillPath($tileBrush, $path)

    $borderPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(150, 47, 198, 132), [Math]::Max(1.5, 3.0 * $s))
    $g.DrawPath($borderPen, $path)

    # Circular "time machine" arrow (mint) with a clock hand.
    $mint = [System.Drawing.Color]::FromArgb(255, 47, 198, 132)
    $penW = [Math]::Max(2.0, 9.0 * $s)
    $pen = New-Object System.Drawing.Pen($mint, $penW)
    $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round

    $arcX = 24.0 * $s
    $arcY = 24.0 * $s
    $arcW = 52.0 * $s
    $g.DrawArc($pen, $arcX, $arcY, $arcW, $arcW, -55.0, 300.0)

    # Arrow head near the arc's start (upper-right, pointing back/left).
    $cx = 50.0 * $s
    $cy = 50.0 * $s
    $r = 26.0 * $s
    $ang = (-55.0 - 360.0 * 0.02) * [Math]::PI / 180.0
    $tipX = $cx + $r * [Math]::Cos($ang)
    $tipY = $cy + $r * [Math]::Sin($ang)
    $head = [Math]::Max(7.0, 18.0 * $s)
    $arrow = New-Object System.Drawing.Drawing2D.GraphicsPath
    $arrow.AddPolygon(@(
        (New-Object System.Drawing.PointF(($tipX - $head * 0.95), ($tipY - $head * 0.15))),
        (New-Object System.Drawing.PointF(($tipX + $head * 0.25), ($tipY - $head * 0.75))),
        (New-Object System.Drawing.PointF(($tipX + $head * 0.35), ($tipY + $head * 0.45)))
    ))
    $mintBrush = New-Object System.Drawing.SolidBrush($mint)
    $g.FillPath($mintBrush, $arrow)

    # Clock hands inside the ring.
    $handPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 214, 255, 236), [Math]::Max(2.0, 6.0 * $s))
    $handPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $handPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawLine($handPen, (50.0 * $s), (50.0 * $s), (50.0 * $s), (37.0 * $s))
    $g.DrawLine($handPen, (50.0 * $s), (50.0 * $s), (60.0 * $s), (56.0 * $s))
    $dotBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 214, 255, 236))
    $dotR = [Math]::Max(1.5, 4.5 * $s)
    $g.FillEllipse($dotBrush, (50.0 * $s - $dotR), (50.0 * $s - $dotR), (2 * $dotR), (2 * $dotR))

    $g.Dispose()
    return $bmp
}

function Save-Png {
    param([System.Drawing.Bitmap]$Bitmap, [string]$Path)
    $Bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
}

# Standard Tauri icon set.
$pngSizes = [ordered]@{
    '32x32.png'        = 32
    '128x128.png'      = 128
    '128x128@2x.png'   = 256
    'icon.png'         = 512
    'Square30x30Logo.png'  = 30
    'Square44x44Logo.png'  = 44
    'Square71x71Logo.png'  = 71
    'Square89x89Logo.png'  = 89
    'Square107x107Logo.png' = 107
    'Square142x142Logo.png' = 142
    'Square150x150Logo.png' = 150
    'Square284x284Logo.png' = 284
    'Square310x310Logo.png' = 310
    'StoreLogo.png'    = 50
}
foreach ($name in $pngSizes.Keys) {
    $size = $pngSizes[$name]
    $bmp = New-SnapbackBitmap -Size $size
    Save-Png -Bitmap $bmp -Path (Join-Path $OutDir $name)
    $bmp.Dispose()
}

# Multi-resolution ICO (PNG-compressed entries, supported since Vista).
$icoSizes = @(16, 24, 32, 48, 64, 128, 256)
$frames = @()
foreach ($size in $icoSizes) {
    $bmp = New-SnapbackBitmap -Size $size
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $frames += ,@($size, $ms.ToArray())
    $ms.Dispose()
    $bmp.Dispose()
}

$icoPath = Join-Path $OutDir 'icon.ico'
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)
try {
    $bw.Write([uint16]0)                # reserved
    $bw.Write([uint16]1)                # type: icon
    $bw.Write([uint16]$frames.Count)    # count
    $offset = 6 + 16 * $frames.Count
    foreach ($frame in $frames) {
        $size = [int]$frame[0]
        $bytes = [byte[]]$frame[1]
        $bw.Write([byte]($(if ($size -ge 256) { 0 } else { $size })))
        $bw.Write([byte]($(if ($size -ge 256) { 0 } else { $size })))
        $bw.Write([byte]0)              # color palette
        $bw.Write([byte]0)              # reserved
        $bw.Write([uint16]1)            # planes
        $bw.Write([uint16]32)           # bits per pixel
        $bw.Write([uint32]$bytes.Length)
        $bw.Write([uint32]$offset)
        $offset += $bytes.Length
    }
    foreach ($frame in $frames) {
        $bw.Write([byte[]]$frame[1])
    }
} finally {
    $bw.Dispose()
    $fs.Dispose()
}

Write-Host ("Ikon dibuat di {0}" -f (Resolve-Path $OutDir).Path)
