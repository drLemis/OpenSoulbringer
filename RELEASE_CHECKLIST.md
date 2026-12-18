# Release Checklist for vX.Y.Z

## Automated (triggered by `git push origin vX.Y.Z`)

- [ ] CI passes on tag (build, test, clippy, fmt)
- [ ] Binaries built + signed (if Artifact Signing configured)
- [ ] Zip + SHA256SUMS.txt created
- [ ] VirusTotal scan posted to release
- [ ] GitHub Release published with assets

## Manual (5 min, after release visible on GitHub)

- [ ] Download `opensoulbringer-vX.Y.Z-windows-x64.zip` from GitHub Releases
- [ ] Extract `opensoulbringer.exe` and `opensoulbringer-launcher.exe`
- [ ] Submit each `.exe` to Microsoft WDSI:
    - Portal: https://microsoft.com/en-us/wdsi/filesubmission
    - Persona: "Software developer"
    - Classification: "Incorrectly detected as PUA"
    - Notes: "Open-source game engine reimplementation. MIT licensed. Source: https://github.com/drLemis/OpenSoulbringer/releases/tag/vX.Y.Z"
- [ ] Add team emails to submission access (if any)
- [ ] (Optional) Verify download + run on clean Windows VM