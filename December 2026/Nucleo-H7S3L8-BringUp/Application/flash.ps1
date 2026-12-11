param([string]$Binary)

$Elf = "$Binary.elf"
Copy-Item -Force $Binary $Elf

$CubeBin = "C:\Program Files\STMicroelectronics\STM32Cube\STM32CubeProgrammer\bin"
$Cli = Join-Path $CubeBin "STM32_Programmer_CLI.exe"
$Loader = Get-ChildItem (Join-Path $CubeBin "ExternalLoader") -Filter "MX25UW25645G_NUCLEO-H7S3L8*.stldr" |
    Select-Object -First 1 -ExpandProperty FullName

if (-not $Loader) 
{
    Write-Error "External loader MX25UW25645G_NUCLEO-H7S3L8*.stldr not found under $CubeBin\ExternalLoader"
    exit 1
}

& $Cli -c port=SWD -el $Loader -w $Elf -v -rst
exit $LASTEXITCODE