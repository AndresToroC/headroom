# Draws the NSIS installer images with the app's logo and colors.
# Run from anywhere: powershell -ExecutionPolicy Bypass -File scripts/installer-images.ps1
Add-Type -AssemblyName System.Drawing

$out = Join-Path $PSScriptRoot '..\src-tauri\installer'
New-Item -ItemType Directory -Force $out | Out-Null

$blue  = [System.Drawing.Color]::FromArgb(0, 95, 184)
$ink   = [System.Drawing.Color]::FromArgb(27, 28, 31)
$white = [System.Drawing.Color]::White

function New-RoundRect([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function Add-Shape($g, $color, [single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $brush = New-Object System.Drawing.SolidBrush $color
    $path = New-RoundRect $x $y $w $h $r
    $g.FillPath($brush, $path)
    $path.Dispose(); $brush.Dispose()
}

# Same geometry as app-icon.svg (20 x 20 units)
function Add-Logo($g, [single]$x, [single]$y, [single]$size, $back, $bar) {
    $u = $size / 18
    Add-Shape $g $back $x $y $size $size (5 * $u)
    $rows = @(@(4.5, 10, 255), @(8, 6.5, 209), @(11.5, 3, 163))
    foreach ($row in $rows) {
        $c = [System.Drawing.Color]::FromArgb($row[2], $bar)
        Add-Shape $g $c ($x + 4 * $u) ($y + $row[0] * $u) ($row[1] * $u) (2 * $u) $u
    }
}

function Save-Image([int]$w, [int]$h, $background, [string]$name, [scriptblock]$draw) {
    # NSIS needs uncompressed bitmaps without an alpha channel
    $bmp = New-Object System.Drawing.Bitmap $w, $h, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.TextRenderingHint = 'AntiAliasGridFit'
    $g.Clear($background)
    & $draw $g
    $g.Dispose()
    $bmp.Save((Join-Path $out $name), [System.Drawing.Imaging.ImageFormat]::Bmp)
    $bmp.Dispose()
}

# Welcome and finish pages
Save-Image 164 314 $blue 'sidebar.bmp' {
    param($g)
    Add-Logo $g 22 30 52 $white $blue
    $font = New-Object System.Drawing.Font 'Segoe UI', 20, ([System.Drawing.FontStyle]::Bold), ([System.Drawing.GraphicsUnit]::Pixel)
    $g.DrawString('Headroom', $font, [System.Drawing.Brushes]::White, 18, 96)
    Add-Shape $g $white 22 236 120 10 5
    Add-Shape $g ([System.Drawing.Color]::FromArgb(209, $white)) 22 256 78 10 5
    Add-Shape $g ([System.Drawing.Color]::FromArgb(163, $white)) 22 276 36 10 5
    $font.Dispose()
}

# Header of the other pages
Save-Image 150 57 $white 'header.bmp' {
    param($g)
    Add-Logo $g 12 13 31 $blue $white
    $font = New-Object System.Drawing.Font 'Segoe UI', 17, ([System.Drawing.FontStyle]::Bold), ([System.Drawing.GraphicsUnit]::Pixel)
    $brush = New-Object System.Drawing.SolidBrush $ink
    $g.DrawString('Headroom', $font, $brush, 50, 16)
    $font.Dispose(); $brush.Dispose()
}

Write-Output "Images written to $((Resolve-Path $out).Path)"
