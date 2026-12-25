# Genera los iconos y las imagenes del instalador. Uso: powershell -File assets\crear-logos.ps1
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'
$out = $PSScriptRoot

function New-Canvas($w, $h) {
    $b = New-Object Drawing.Bitmap $w, $h, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [Drawing.Graphics]::FromImage($b)
    $g.SmoothingMode = 'AntiAlias'; $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'; $g.TextRenderingHint = 'AntiAliasGridFit'
    return $b, $g
}
function C([string]$hex, [int]$a = 255) { [Drawing.Color]::FromArgb($a, [Drawing.ColorTranslator]::FromHtml($hex)) }
function New-Gradient($x, $y, $w, $h, $c1, $c2, $angle) {
    New-Object Drawing.Drawing2D.LinearGradientBrush (New-Object Drawing.RectangleF $x, $y, $w, $h), $c1, $c2, $angle
}
function New-Round([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object Drawing.Drawing2D.GraphicsPath; $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90); $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90); $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure(); return , $p
}
function New-Points([single[]]$v) { $l = for ($i = 0; $i -lt $v.Count; $i += 2) { New-Object Drawing.PointF $v[$i], $v[$i + 1] }; return , [Drawing.PointF[]]$l }

# Emblema en un lienzo de 256: hoja blanca con un rayo.
function Draw-Emblem($g, [single]$x, [single]$y, [single]$size, $c1, $c2, $bolt) {
    $st = $g.Save()
    $g.TranslateTransform($x, $y); $g.ScaleTransform($size / 256, $size / 256)
    $box = New-Round 8 8 240 240 56
    $g.FillPath((New-Gradient 0 0 256 256 $c1 $c2 50), $box)
    $g.SetClip($box)
    $g.FillEllipse((New-Object Drawing.SolidBrush (C '#FFFFFF' 26)), -70, -120, 330, 240)
    $g.ResetClip()
    $leaf = New-Object Drawing.Drawing2D.GraphicsPath
    $leaf.AddBeziers((New-Points 206, 48, 214, 140, 190, 206, 116, 206, 72, 206, 46, 176, 50, 136, 56, 76, 120, 58, 206, 48))
    $leaf.CloseFigure()
    $g.FillPath((New-Gradient 40 40 176 176 (C '#FFFFFF') (C '#E2FBEF') 60), $leaf)
    $pen = New-Object Drawing.Pen (C '#FFFFFF'), 14; $pen.StartCap = 'Round'; $pen.EndCap = 'Round'
    $g.DrawBezier($pen, 46, 220, 54, 204, 62, 192, 76, 178)
    $g.FillPolygon((New-Object Drawing.SolidBrush $bolt), (New-Points 146, 80, 96, 142, 126, 142, 112, 188, 166, 122, 134, 122))
    $g.Restore($st)
}

function Get-Png($bmp) { $m = New-Object IO.MemoryStream; $bmp.Save($m, [Drawing.Imaging.ImageFormat]::Png); return , $m.ToArray() }

function Save-Icon($name, $c1, $c2, $bolt) {
    $sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
    $big, $g = New-Canvas 1024 1024
    Draw-Emblem $g 0 0 1024 $c1 $c2 $bolt; $g.Dispose()
    $pngs = foreach ($s in $sizes) {
        # Reduce a la mitad por pasos para que los tamanos pequenos queden nitidos.
        $cur = $big
        while ($cur.Width / 2 -ge $s) { $n, $g = New-Canvas ($cur.Width / 2) ($cur.Width / 2); $g.DrawImage($cur, 0, 0, $n.Width, $n.Width); $g.Dispose(); $cur = $n }
        if ($cur.Width -ne $s) { $n, $g = New-Canvas $s $s; $g.DrawImage($cur, 0, 0, $s, $s); $g.Dispose(); $cur = $n }
        if ($s -eq 256) { $cur.Save("$out\$name-256.png", [Drawing.Imaging.ImageFormat]::Png) }
        , (Get-Png $cur)
    }
    $f = New-Object IO.MemoryStream; $w = New-Object IO.BinaryWriter $f
    $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
    $off = 6 + 16 * $sizes.Count
    for ($i = 0; $i -lt $sizes.Count; $i++) {
        $s = $sizes[$i] % 256
        $w.Write([byte]$s); $w.Write([byte]$s); $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]32)
        $w.Write([uint32]$pngs[$i].Length); $w.Write([uint32]$off); $off += $pngs[$i].Length
    }
    foreach ($p in $pngs) { $w.Write([byte[]]$p) }
    [IO.File]::WriteAllBytes("$out\$name.ico", $f.ToArray())
}

# Lateral de bienvenida (proporcion 164:314) con hojas, circulos y destellos.
function Save-Side($name, $c1, $c2, $c3) {
    $w = 656; $h = 1256
    $b, $g = New-Canvas $w $h
    $br = New-Gradient 0 0 $w $h $c1 $c3 65
    $bl = New-Object Drawing.Drawing2D.ColorBlend 3; $bl.Colors = $c1, $c2, $c3; $bl.Positions = 0, 0.5, 1; $br.InterpolationColors = $bl
    $g.FillRectangle($br, 0, 0, $w, $h)
    foreach ($c in (-180, -160, 620, 22), (260, 820, 640, 18), (-240, 700, 520, 14)) { $g.FillEllipse((New-Object Drawing.SolidBrush (C '#FFFFFF' $c[3])), $c[0], $c[1], $c[2], $c[2]) }
    foreach ($r in 230, 290, 350) { $g.DrawEllipse((New-Object Drawing.Pen (C '#FFFFFF' 34), 3), $w / 2 - $r, 430 - $r, 2 * $r, 2 * $r) }
    foreach ($l in (90, 960, 1.0, -20, 40), (420, 1040, 1.5, 25, 34), (500, 120, 0.8, 60, 46), (70, 130, 0.6, -50, 40), (260, 1130, 0.7, 100, 30)) {
        $st = $g.Save(); $g.TranslateTransform($l[0], $l[1]); $g.RotateTransform($l[3]); $g.ScaleTransform($l[2], $l[2])
        $p = New-Object Drawing.Drawing2D.GraphicsPath
        $p.AddBeziers((New-Points 0, 0, 20, -60, 90, -70, 130, -50, 120, 10, 60, 40, 0, 0)); $p.CloseFigure()
        $g.FillPath((New-Object Drawing.SolidBrush (C '#FFFFFF' $l[4])), $p)
        $g.DrawBezier((New-Object Drawing.Pen (C '#FFFFFF' 60), 3), 0, 0, 40, -10, 80, -30, 118, -46)
        $g.Restore($st)
    }
    foreach ($s in (120, 300, 14), (560, 330, 20), (540, 700, 12), (100, 640, 18), (330, 90, 10)) {
        $x, $y, $r = $s; $q = $r / 4
        $g.FillPolygon((New-Object Drawing.SolidBrush (C '#FFFFFF' 200)), (New-Points $x, ($y - $r), ($x + $q), ($y - $q), ($x + $r), $y, ($x + $q), ($y + $q), $x, ($y + $r), ($x - $q), ($y + $q), ($x - $r), $y, ($x - $q), ($y - $q)))
    }
    for ($i = 10; $i -ge 1; $i--) { $g.FillPath((New-Object Drawing.SolidBrush (C '#00221A' 9)), (New-Round (178 - 2 * $i) (290 - 2 * $i) (300 + 4 * $i) (300 + 4 * $i) (70 + $i))) }
    Draw-Emblem $g 168 270 320 (C '#34E29B') (C '#0B8F8A') (C '#0A9A78')
    $fmt = New-Object Drawing.StringFormat; $fmt.Alignment = 'Center'
    $white = New-Object Drawing.SolidBrush (C '#FFFFFF')
    $g.DrawString('EcoPanel', (New-Object Drawing.Font 'Segoe UI Semibold', 88, 'Regular', 'Pixel'), $white, ($w / 2), 660, $fmt)
    $g.DrawString("Menos consumo,`nmás batería", (New-Object Drawing.Font 'Segoe UI', 42, 'Regular', 'Pixel'), (New-Object Drawing.SolidBrush (C '#FFFFFF' 215)), ($w / 2), 780, $fmt)
    $g.Dispose(); $b.Save("$out\$name.png", [Drawing.Imaging.ImageFormat]::Png)
}

Save-Icon 'ecopanel' (C '#2BB8F0') (C '#0A5FB4') (C '#0C74C4')
Save-Icon 'ecopanel-saver' (C '#34E29B') (C '#0B8F8A') (C '#0A9A78')
Save-Side 'instalador-claro' (C '#1CC8A0') (C '#0C9C98') (C '#0B5F9E')
Save-Side 'instalador-oscuro' (C '#0E7F6B') (C '#0A5A66') (C '#0A2C52')
Get-ChildItem $out | Select-Object Name, Length
