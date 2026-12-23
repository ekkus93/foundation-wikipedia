# REM-019.1: Windows and macOS install checklist for the owner (2026-12-23)

**Remediation ID:** REM-019.1. **Owner decision:** 18h — the owner installs and starts the NSIS and .dmg packages on real machines and reports back. No checklist box is ticked by this document.

CI builds both packages and launches a development build on Windows Server 2022 and macOS 15, but nothing has run the installers themselves. This list is what to do on each machine. It takes about 15 minutes per machine.

## Get the packages

1. Start the `Desktop Windows and macOS` workflow by hand on the release-candidate head (Actions → Desktop Windows and macOS → Run workflow), or ask for it to be started.
2. From the finished run, download the artifacts `foundation-library-nsis` (Windows) and `foundation-library-dmg` (macOS). Each holds the package and a `SHA256SUMS` file.
3. Check the package: Windows PowerShell `Get-FileHash '.\Foundation Library_0.1.0_x64-setup.exe'`; macOS `shasum -a 256 'Foundation Library_0.1.0_aarch64.dmg'`. The hash must match `SHA256SUMS`.
4. Write down the run number and the head commit.

## On each machine

Both packages are unsigned (REM-019.4/019.5 are still open), so a warning on first launch is expected.

| # | Step | Windows | macOS |
|---|---|---|---|
| 1 | Install | Run the `.exe`. SmartScreen: More info → Run anyway. Accept the defaults. | Open the `.dmg`, drag the app to Applications. |
| 2 | Turn the network off | Wi-Fi off / cable out | Wi-Fi off |
| 3 | First start | Start menu → Foundation Library | Applications → right-click → Open → Open (Gatekeeper) |
| 4 | It opens with no network | Window appears, no error, no request for the Internet | same |
| 5 | Add a pack | Settings → Wikipedia & Offline Data → **Import a .wpack file** → pick an official pack (e.g. `enwiki-chemistry-01.wpack`) → **Install** after the review; it shows as official | same |
| 6 | Read and search | Search a word from that pack, open an article, check text, figures and formulas show | same |
| 7 | Chat, offline | Open chat on the article and ask one question with the on-device or keyword option; it answers or says why not, without the network | same |
| 8 | Quit and start again | The pack and the article are still there | same |
| 9 | Licences | Settings → About names the article, model and STIX Two Math font licences and lists the open-source licences | same |
| 10 | Uninstall | Settings → Apps → Foundation Library → Uninstall | Drag the app to the Bin |
| 11 | Data left behind | `%APPDATA%\org.foundationlibrary.reader` still holds the library (the uninstaller keeps user data); delete it by hand if wanted | `~/Library/Application Support/org.foundationlibrary.reader`, same |

## Report back

For each machine: the OS version and CPU (x64 / Apple silicon), the run number, and for each step pass/fail with a screenshot or the exact message for anything that failed. A failure at steps 3–8 is a release blocker; a step 1/3 warning about the unsigned app is expected and not a failure.
