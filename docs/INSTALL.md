# Installing Letterloft

Download from the [releases page](https://github.com/fabwaseem/letterloft/releases) and nowhere else.

The files are not signed. A signature costs money each year, and this is a free project. Windows will therefore warn you. Check the
file first, then follow the steps below.

## Check the download

Each release has a file with SHA-256 checksums. The line for your file must match what PowerShell works out:

```powershell
Get-FileHash .\Letterloft_0.1.0_x64-setup.exe
```

If they differ, delete the file and download it again.

## Windows

1. Open the `.exe`. Windows may say "Windows protected your PC". Choose **More info**, then **Run anyway**.
2. It installs for your account only and needs no administrator.

Letterloft draws its window with Microsoft Edge WebView2, which is part of Windows 11 and most copies of Windows 10. If it is missing, the
installer downloads it from Microsoft.

## Updating and removing

Letterloft does not look for updates. Install a newer version over the old one; your archives, stars and cases stay.

Remove it as you remove any program. Its data folder stays, listed in [Privacy](PRIVACY.md). Delete that folder too if you want nothing
left. Your archives are never in it.
