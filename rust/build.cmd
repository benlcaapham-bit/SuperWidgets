@echo off
rem Cần Rust (rustup.rs): rustup toolchain install stable-x86_64-pc-windows-gnullvm --profile minimal
cd /d "%~dp0"
"%USERPROFILE%\.cargo\bin\cargo.exe" +stable-x86_64-pc-windows-gnullvm build --release %*
