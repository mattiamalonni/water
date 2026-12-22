# Build docs\tide-light.svg and docs\tide-dark.svg, the README animation: the
# macOS windows, then a tide that rises and turns them into the Windows ones.
# It embeds the pictures from docs\screenshots, so run it again after
# screenshots-macos.sh or screenshots-windows.ps1.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
Add-Type -AssemblyName System.Drawing

$W = 1100; $H = 990
# Back to front: the side windows first, tilted, then the one in the middle.
# Each has its centre, top, scale and tilt.
$places = @(
    @{ name = 'reminders'; x = 235; y = 170; s = 0.84; tilt = -5 }
    @{ name = 'settings';  x = 865; y = 170; s = 0.84; tilt = 5 }
    @{ name = 'history';   x = 550; y = 78;  s = 1.0;  tilt = 0 }
)

# One picture, scaled so that its window (without the shadow margin) is 420
# wide, like the Windows one, then placed.
function Picture($file, $margin, $density, $place) {
    $path = (Resolve-Path "docs/screenshots/$file").Path
    $image = [Drawing.Image]::FromFile($path)
    $w = $image.Width / $density; $h = $image.Height / $density
    $image.Dispose()
    $m = $margin / $density
    $data = [Convert]::ToBase64String([IO.File]::ReadAllBytes($path))
    $inv = [Globalization.CultureInfo]::InvariantCulture
    [string]::Format($inv,
        '<g transform="translate({0} {1}) rotate({2}) scale({3})"><image x="{4}" y="{5}" width="{6}" height="{7}" href="data:image/png;base64,{8}"/></g>',
        $place.x, $place.y, $place.tilt, $place.s, (-$w / 2), (-$m), $w, $h, $data)
}

# The water's surface: a sine wave one screen and two periods wide.
$period = 275
$surface = "M $(-$period) 0 q $($period / 4) -26 $($period / 2) 0" + (' t ' + ($period / 2) + ' 0') * (2 * [math]::Ceiling($W / $period) + 3)
$water = "$surface V $(2 * $H) H $(-$period) Z"

# Every copy of the wave moves the same way: macOS for 4 s, the tide comes in,
# Windows for 4 s, the tide goes out.
$low = $H + 40; $high = -130
$rise = "<animateTransform attributeName=`"transform`" type=`"translate`" dur=`"12s`" repeatCount=`"indefinite`" values=`"0 $low;0 $low;0 $high;0 $high;0 $low`" keyTimes=`"0;0.3;0.5;0.8;1`" calcMode=`"spline`" keySplines=`"0 0 1 1;0.45 0 0.25 1;0 0 1 1;0.45 0 0.25 1`"/>"
$drift = "<animateTransform attributeName=`"transform`" type=`"translate`" dur=`"2.6s`" repeatCount=`"indefinite`" from=`"0 0`" to=`"$(-$period) 0`"/>"
function Wave($attributes, $d) {
    "<g transform=`"translate(0 $low)`">$rise<g>$drift<path $attributes d=`"$d`"/></g></g>"
}

foreach ($theme in 'light', 'dark') {
    $ink = if ($theme -eq 'dark') { '#e6edf3' } else { '#1f2328' }
    $mac = ''; $win = ''
    foreach ($place in $places) {
        $mac += Picture "$($place.name)-$theme.png" 56 ($(800 / 420)) $place
        $win += Picture "windows-$($place.name)-$theme.png" 28 1 $place
    }
    $label = "font-family=`"-apple-system,'Segoe UI',Helvetica,Arial,sans-serif`" font-size=`"30`" font-weight=`"600`" text-anchor=`"middle`" fill=`"$ink`""
    $mac = "<text x=`"550`" y=`"40`" $label>Water on macOS</text>$mac"
    $win = "<text x=`"550`" y=`"40`" $label>Water on Windows 11</text>$win"
    $area = "maskUnits=`"userSpaceOnUse`" x=`"0`" y=`"0`" width=`"$W`" height=`"$H`""
    $svg = @"
<svg xmlns="http://www.w3.org/2000/svg" width="$W" height="$H" viewBox="0 0 $W $H" role="img" aria-label="Water's settings window on macOS and on Windows 11">
<defs>
<mask id="above" $area><rect width="$W" height="$H" fill="#fff"/>$(Wave 'fill="#000"' $water)</mask>
<mask id="below" $area>$(Wave 'fill="#fff"' $water)</mask>
</defs>
<g mask="url(#above)">$mac</g>
<g mask="url(#below)">$win</g>
$(Wave 'fill="#3b93f0" fill-opacity="0.16"' "$surface v 70 q -$($period / 4) 26 -$($period / 2) 0$((' t -' + ($period / 2) + ' 0') * (2 * [math]::Ceiling($W / $period) + 3)) Z")
$(Wave 'fill="none" stroke="#5ab4ff" stroke-width="5" stroke-linecap="round"' $surface)
</svg>
"@
    [IO.File]::WriteAllText((Join-Path $PWD "docs/tide-$theme.svg"), $svg, (New-Object Text.UTF8Encoding $false))
}
Get-ChildItem docs/tide-*.svg | Format-Table Name, Length
