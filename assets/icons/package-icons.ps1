# Package the supplied square ReqKit JPEG into each platform icon format.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$repoRoot = Resolve-Path "$PSScriptRoot\..\.."
$source = [Drawing.Image]::FromFile("$PSScriptRoot\reqkit.jpeg")
try {
    if ($source.Width -ne $source.Height) {
        throw "Logo ReqKit harus persegi."
    }
    foreach ($size in 128, 432, 1024) {
        $bitmap = [Drawing.Bitmap]::new($size, $size, [Drawing.Imaging.PixelFormat]::Format24bppRgb)
        try {
            $graphics = [Drawing.Graphics]::FromImage($bitmap)
            try {
                $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
                $graphics.DrawImage($source, 0, 0, $size, $size)
            } finally {
                $graphics.Dispose()
            }
            if ($size -eq 128) {
                $stream = [IO.File]::Create("$PSScriptRoot\reqkit.rgb")
                try {
                    for ($y = 0; $y -lt $size; $y++) {
                        for ($x = 0; $x -lt $size; $x++) {
                            $p = $bitmap.GetPixel($x, $y)
                            $stream.WriteByte($p.R)
                            $stream.WriteByte($p.G)
                            $stream.WriteByte($p.B)
                        }
                    }
                } finally {
                    $stream.Dispose()
                }
            } else {
                $dest = if ($size -eq 432) {
                    'platforms\android\src\main\res\drawable-nodpi\reqkit.png'
                } else {
                    'platforms\ios\Assets.xcassets\AppIcon.appiconset\AppIcon.png'
                }
                $bitmap.Save((Join-Path $repoRoot $dest), [Drawing.Imaging.ImageFormat]::Png)
            }
        } finally {
            $bitmap.Dispose()
        }
    }
} finally {
    $source.Dispose()
}
