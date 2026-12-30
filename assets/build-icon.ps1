# Rebuild the original vector artwork in app.svg with Windows WPF.
# This tool is optional. Cargo consumes the included app.ico directly.
[CmdletBinding()]
param([string]$Output = (Join-Path $PSScriptRoot 'app.ico'), [string]$PreviewDir)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationCore,WindowsBase
[xml]$vector = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $PSScriptRoot 'app.svg')
$brushes = @{}
foreach ($gradient in $vector.svg.defs.linearGradient) {
    $brush = [System.Windows.Media.LinearGradientBrush]::new()
    $brush.StartPoint = [System.Windows.Point]::new([double]$gradient.x1,[double]$gradient.y1)
    $brush.EndPoint = [System.Windows.Point]::new([double]$gradient.x2,[double]$gradient.y2)
    foreach ($item in $gradient.stop) {
        $color = [System.Windows.Media.ColorConverter]::ConvertFromString($item.'stop-color')
        $brush.GradientStops.Add([System.Windows.Media.GradientStop]::new($color,[double]$item.offset))
    }
    $brush.Freeze()
    $brushes[[string]$gradient.id] = $brush
}
function New-FolioPng {
    param([int]$Pixels)
    $scale = $Pixels * 4.0 / 256.0
    $drawing = [System.Windows.Media.DrawingVisual]::new()
    $paint = $drawing.RenderOpen()
    $paint.PushTransform([System.Windows.Media.ScaleTransform]::new($scale,$scale))
    foreach ($path in $vector.svg.path) {
        if ($path.fill -match '^url\(#(\w+)\)$') {
            $fill = $brushes[$Matches[1]]
        } else {
            $color = [System.Windows.Media.ColorConverter]::ConvertFromString($path.fill)
            $fill = [System.Windows.Media.SolidColorBrush]::new($color)
        }
        if ($path.'fill-opacity') { $paint.PushOpacity([double]$path.'fill-opacity') }
        $paint.DrawGeometry($fill,$null,[System.Windows.Media.Geometry]::Parse($path.d))
        if ($path.'fill-opacity') { $paint.Pop() }
    }
    $paint.Pop()
    $paint.Close()
    $hi = [System.Windows.Media.Imaging.RenderTargetBitmap]::new(
        4*$Pixels,4*$Pixels,96,96,[System.Windows.Media.PixelFormats]::Pbgra32)
    $hi.Render($drawing)
    $bitmap = [System.Windows.Media.Imaging.TransformedBitmap]::new(
        $hi,[System.Windows.Media.ScaleTransform]::new(0.25,0.25))
    $encoder = [System.Windows.Media.Imaging.PngBitmapEncoder]::new()
    $encoder.Frames.Add([System.Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $stream = [System.IO.MemoryStream]::new()
    try {
        $encoder.Save($stream)
        return ,$stream.ToArray()
    } finally { $stream.Dispose() }
}
$sizes = @(16,20,24,28,32,40,48,64,96,128,256)
$images = @{}
if ($PreviewDir) { [void][System.IO.Directory]::CreateDirectory($PreviewDir) }
foreach ($size in $sizes) {
    $images[$size] = New-FolioPng $size
    if ($PreviewDir) {
        [System.IO.File]::WriteAllBytes((Join-Path $PreviewDir "FolioLab-$size.png"),$images[$size])
    }
}
$buf = [System.IO.MemoryStream]::new()
$writer = [System.IO.BinaryWriter]::new($buf)
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    $offset = 6 + 16*$sizes.Count
    foreach ($size in $sizes) {
        $writer.Write([byte]($size % 256))
        $writer.Write([byte]($size % 256))
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$images[$size].Length)
        $writer.Write([uint32]$offset)
        $offset += $images[$size].Length
    }
    foreach ($size in $sizes) { $writer.Write([byte[]]$images[$size]) }
    $writer.Flush()
    [System.IO.File]::WriteAllBytes($Output,$buf.ToArray())
} finally { $writer.Dispose(); $buf.Dispose() }
