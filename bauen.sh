#!/bin/bash
# Baut Rigly.exe, den Sensor-Helfer und den Installer (Linux: rust + mingw + mono-mcs + nsis)
set -e
cd "$(dirname "$0")"
V=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
cargo build --release --target x86_64-pc-windows-gnu
mcs -platform:x64 -target:exe -out:sensor/RiglySensoren.exe -r:sensor/lib/LibreHardwareMonitorLib.dll -r:System.Management.dll sensor/RiglySensoren.cs
rm -rf dist; mkdir -p dist/Sensoren
cp target/x86_64-pc-windows-gnu/release/Rigly.exe dist/
python3 installer/reloc.py dist/Rigly.exe
cp sensor/RiglySensoren.exe sensor/RiglySensoren.exe.config sensor/lib/* dist/Sensoren/
makensis -V2 -INPUTCHARSET UTF8 -DV=$V installer/rigly.nsi
ls -la Rigly-Setup.exe dist/Rigly.exe
