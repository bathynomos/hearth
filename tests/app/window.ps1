# Starts the app with a game to look for, checks that its window is there and that it says
# nothing wrong of its pages, and keeps a picture of the screen.
#
#     tests/app/window.ps1 <bathynomos-companion.exe> <picture.png>

param(
    [Parameter(Mandatory)] [string] $App,
    [Parameter(Mandatory)] [string] $Picture
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing, System.Windows.Forms

$games = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid()))
[IO.File]::WriteAllBytes((Join-Path $games 'Tidewater.gba'), [byte[]]::new(4MB))
$messages = Join-Path $games 'messages.txt'

# Qt writes to a debugger when a program has no console.
$env:QT_FORCE_STDERR_LOGGING = '1'
$process = Start-Process -FilePath (Resolve-Path $App) -ArgumentList "`"$games`"" `
    -RedirectStandardError $messages -PassThru
try {
    $end = (Get-Date).AddSeconds(60)
    while (-not $process.HasExited -and $process.MainWindowHandle -eq 0 -and (Get-Date) -lt $end) {
        Start-Sleep -Milliseconds 500
        $process.Refresh()
    }
    # The first picture of the window, with the game.
    Start-Sleep -Seconds 5
    $process.Refresh()

    $screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = [Drawing.Bitmap]::new($screen.Width, $screen.Height)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($screen.Location, [Drawing.Point]::Empty, $screen.Size)
    $bitmap.Save($Picture, [Drawing.Imaging.ImageFormat]::Png)

    $said = Get-Content -Raw $messages
    if ($said) { Write-Host $said }
    if ($process.HasExited) { throw "the app ended with $($process.ExitCode)" }
    if ($process.MainWindowTitle -ne 'BathynomOS') { throw 'the app has no window' }
    if ($said -match 'qrc:|ERROR|WARN') { throw 'the app said that something is wrong' }
}
finally {
    if (-not $process.HasExited) { $process.Kill() }
}
