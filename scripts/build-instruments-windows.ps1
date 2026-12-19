# Run with PowerShell 7, VS 2022, CMake, Ninja, Rust MSVC and WiX v3.14.
# -TestInstall is reserved for disposable clean Windows CI runners.
[CmdletBinding()]
param([switch]$TestInstall)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
function Check-Step([string]$label) {
    if ($LASTEXITCODE -ne 0) { throw "$label failed with exit code $LASTEXITCODE" }
}
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Use 64-bit PowerShell 7 on Windows.' }
if ($TestInstall -and ($env:GITHUB_ACTIONS -ne 'true' -or $env:NOTE_RUNNER_TYPE -ne 'github-hosted')) {
    throw 'Only run the install and removal test on an isolated GitHub-hosted runner.'
}
$root = (Resolve-Path "$PSScriptRoot\..").Path
$build = if ($env:NOTE_INSTRUMENT_BUILD) { [IO.Path]::GetFullPath($env:NOTE_INSTRUMENT_BUILD) } else { "$root\artifacts\instrument-build" }
$cmake = "$build\cmake"
$out = "$build\verified"
$src = "$root\plugins\instrument"
$version = [regex]::Match((Get-Content "$src\CMakeLists.txt" -Raw), 'project\(NoteInstruments VERSION (\d+\.\d+\.\d+) ').Groups[1].Value
if (!$version) { throw 'Missing instrument version' }
$stem = "NOTE-Instruments-$version-Windows-x64"
$msi = "$build\$stem.msi"
$env:CARGO_TARGET_DIR = "$build\target"
$env:RUSTFLAGS = '-Ctarget-feature=+crt-static'
$env:CMAKE_BUILD_PARALLEL_LEVEL = '3'
$target = 'x86_64-pc-windows-msvc'
$manifest = "$root\rust\note-plugin\Cargo.toml"
New-Item -ItemType Directory -Force -Path $build | Out-Null
if ($env:VSCMD_ARG_TGT_ARCH -ne 'x64') {
    $vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (!$vs) { throw 'Install Visual Studio C++ x64 tools' }
    Import-Module "$vs\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
    Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64'
}
$wix = if ($env:WIX) { Join-Path $env:WIX 'bin' } else { (Get-Command candle.exe).Source | Split-Path }
rustc -V
cmake --version
cargo build --release --locked --manifest-path $manifest --target $target
Check-Step 'Rust instrument'
$lib = "$env:CARGO_TARGET_DIR\$target\release\note_plugin.lib"
$options = @('-DCMAKE_BUILD_TYPE=Release','-DNOTE_TEST_HOST=ON',"-DNOTE_RUST_LIBRARY=$($lib.Replace('\','/'))")
if ($env:NOTE_JUCE_SOURCE) { $options += "-DFETCHCONTENT_SOURCE_DIR_JUCE=$($env:NOTE_JUCE_SOURCE.Replace('\','/'))" }
cmake -S $src -B $cmake -G Ninja @options
Check-Step 'CMake configuration'
cmake --build $cmake --config Release --target NoteInstruments_VST3 NoteHostProbe NoteSnapshot
Check-Step 'Windows VST3 and test tools'
cargo test --locked --release --manifest-path $manifest --target $target
Check-Step 'Rust audio tests'
$bundle = "$cmake\NoteInstruments_artefacts\Release\VST3\NOTE Instruments.vst3"
$module = 'Contents\x86_64-win\NOTE Instruments.vst3'
$info = 'Contents\Resources\moduleinfo.json'
$probe = "$cmake\NoteHostProbe_artefacts\Release\NoteHostProbe.exe"
if (!(Test-Path "$bundle\$info") -or !(Test-Path "$bundle\$module")) { throw 'Incomplete VST3 bundle' }
$imports = dumpbin /dependents "$bundle\$module"
Check-Step 'Inspect Windows imports'
$imports | Write-Output
if ($imports -match '^\s+(?:MSVCP|VCRUNTIME|CONCRT)\d+.*\.dll') { throw 'Unexpected Visual C++ runtime dependency' }
& $probe $bundle | Tee-Object -FilePath "$build\probe.txt"
Check-Step 'VST3 host test'
& "$cmake\NoteSnapshot.exe" "$build\editor.png" default 26
Check-Step 'Constellation editor test'
# Use the repository license for the installer, and include the plain original.
$license = (Get-Content "$root\LICENSE" -Raw).Replace('\','\\').Replace('{','\{').Replace('}','\}') -replace '\r?\n', '\par '
Set-Content "$build\license.rtf" ('{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\f0\fs18 ' + $license + '}') -Encoding ascii
& "$wix\candle.exe" -nologo -arch x64 "-dBundle=$bundle" "-dRoot=$root" "-dVersion=$version" "-dLicense=$build\license.rtf" -out "$build\note.wixobj" "$src\installer\windows.wxs"
Check-Step 'WiX compile'
& "$wix\light.exe" -nologo -ext WixUIExtension -out $msi "$build\note.wixobj"
Check-Step 'WiX link'
if ($TestInstall) {
    $installed = "$env:CommonProgramFiles\VST3\NOTE Instruments.vst3"
    if (Test-Path $installed) { throw 'Expected clean runner before MSI test' }
    function Run-Msi([string]$verb, [string]$log) {
        $proc = Start-Process -FilePath msiexec.exe -ArgumentList "$verb `"$msi`" /qn /norestart /l*v `"$build\$log.log`"" -Wait -PassThru
        if ($proc.ExitCode -ne 0) { throw "Windows Installer $log failed with $($proc.ExitCode)" }
    }
    Run-Msi '/i' 'install'
    try {
        foreach ($rel in @($module, $info)) {
            if ((Get-FileHash "$installed\$rel").Hash -ne (Get-FileHash "$bundle\$rel").Hash) { throw "MSI changed $rel" }
        }
        & $probe $installed | Tee-Object -FilePath "$build\installed.txt"
        Check-Step 'Installed VST3 host test'
    } finally { Run-Msi '/x' 'uninstall' }
    if (Test-Path $installed) { throw 'Uninstall left VST3 files behind' }
    Write-Output 'PASS install, hash, host playback, editor, uninstall'
}
New-Item -ItemType Directory -Force -Path $out | Out-Null
Copy-Item $msi,"$build\probe.txt","$build\editor.png" -Destination $out -Force
if ($TestInstall) { Copy-Item "$build\installed.txt" -Destination $out -Force }
$hash = (Get-FileHash $msi -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content "$out\$stem.msi.sha256" "$hash  $stem.msi" -Encoding ascii
Write-Output "$stem.msi SHA-256 $hash"
