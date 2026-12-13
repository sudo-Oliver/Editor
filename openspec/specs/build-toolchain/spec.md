# build-toolchain Specification

## Purpose
How the editor finds compilers and installs the ones it can, with checked downloads, so that the user gets the right TeX and nothing outside the app's own folder is touched without consent.

## Requirements

### Requirement: Only the complete TeX counts as the editor's TeX
The system SHALL use MacTeX on the Mac and TeX Live on Windows as the one TeX for builds, and it SHALL win over every other TeX on the `PATH`. BasicTeX, TinyTeX, MacPorts, Homebrew TeX and MiKTeX SHALL be used only when no complete TeX exists and the user chose to keep them.

#### Scenario: MacTeX beside BasicTeX
- **WHEN** MacTeX and BasicTeX are both installed, even if `/Library/TeX/texbin` links to BasicTeX
- **THEN** MacTeX's programs are the ones that run

#### Scenario: What counts as complete MacTeX
- **WHEN** a TeX's year folder is named by the year alone (BasicTeX's is `2026basic`) and it has `tlmgr`, `biber` and `pdflatex`
- **THEN** it is a complete MacTeX

#### Scenario: What counts as TeX Live on Windows
- **WHEN** a programs folder has `tlmgr.bat` next to `pdflatex.exe`
- **THEN** it is a complete TeX Live, the app's own in `%LOCALAPPDATA%\Programs\TeXLive` first, else the newest year under `C:\texlive`

### Requirement: Finding programs works for apps started from the desktop
The system SHALL find programs in the usual install folders even when the app was started without the shell's `PATH`: Homebrew's folders and `/Library/TeX/texbin` on the Mac, and on Windows the folders installers use, trying the executable endings of the platform. Tools the app installed itself SHALL be searched last, so that a tool the user installed wins. A missing program SHALL be searched again each time so that a new install shows at once.

#### Scenario: Started from Finder
- **WHEN** the app is started from Finder and Typst is in `/opt/homebrew/bin`
- **THEN** Typst is found

#### Scenario: Batch files on Windows
- **WHEN** a program is a batch file such as `tlmgr.bat`
- **THEN** it is found by its plain name

### Requirement: Paths given to compilers are plain
The system SHALL strip the `\\?\` and `\\?\UNC\` prefixes from paths on Windows that go to TeX, Typst, Tectonic and Pandoc, such as extra TeX folders, because those programs refuse them. Folder lists for TeX SHALL be separated by `;` on Windows and `:` elsewhere.

#### Scenario: Extended path
- **WHEN** a canonical path is `\\?\C:\Users\me\theme`
- **THEN** the compiler receives `C:\Users\me\theme`

#### Scenario: Network path
- **WHEN** a canonical path is `\\?\UNC\server\share\x`
- **THEN** the compiler receives `\\server\share\x`

### Requirement: Downloads are checked before anything runs
The system SHALL check each downloaded compiler archive against a checksum pinned in the app, and SHALL refuse an archive whose listing leads outside its folder or that holds no program. A failed check SHALL install nothing. The tool lands in the app's own folder, which is the only place changed.

#### Scenario: Wrong checksum
- **WHEN** the downloaded file does not match its pinned checksum
- **THEN** the install fails with "not the expected file, so it was not installed" and nothing is placed

#### Scenario: Stopped download
- **WHEN** the user cancels
- **THEN** nothing is installed

### Requirement: MacTeX installs with consent and a verified package
The system SHALL download MacTeX.pkg, check its published checksum and its signature (its author's Developer ID), and install it through macOS's own password dialog, saying beforehand that the dialog comes and that the app never sees the password. A finished download SHALL be kept until installed and reused by a second try; an interrupted one SHALL resume.

#### Scenario: Password dialog closed
- **WHEN** the user closes the password dialog
- **THEN** the status says MacTeX was not installed since the dialog was closed, and the download stays for the next try

#### Scenario: Wrong signer
- **WHEN** the package is not signed by the expected author
- **THEN** it is not installed

### Requirement: TeX Live on Windows installs for the user alone
The system SHALL install the full TeX Live on Windows with its official installer, for this user only, without an administrator, into `%LOCALAPPDATA%\Programs\TeXLive`, from one mirror for the installer and its packages, after checking the installer's checksum. It SHALL show progress as packages done, and SHALL say why it stopped if it fails. A half-installed TeX Live SHALL be removed before a new try. The user's `PATH` SHALL change only when no other TeX (MiKTeX or TinyTeX) is there.

#### Scenario: MiKTeX present
- **WHEN** MiKTeX is installed and TeX Live is installed by the app
- **THEN** TeX Live is not put on the `PATH`, and the editor still finds it

#### Scenario: Stopped install
- **WHEN** a TeX Live install was stopped halfway
- **THEN** the next try removes the unfinished folder first

### Requirement: Installs can be removed
The system SHALL remove only what the app itself installed, and SHALL leave a tool from elsewhere alone. Old pinned versions of the app's own tools SHALL be removed when a new version is pinned, and nothing else.

#### Scenario: Removing a tool the user installed
- **WHEN** the user asks to remove a tool that came from Homebrew
- **THEN** it is not deleted by the app

### Requirement: A test compile proves a language works
The system SHALL compile a small test document with the real compiler of each language before saying it works: a LaTeX document with title, sections, math, a footnote, a table and links, or a short Typst document. The test SHALL give up after ten minutes. A failure SHALL say what helps: no internet, the system refusing to run the compiler, or the last line of the compiler's output.

#### Scenario: No internet for Tectonic
- **WHEN** the test fails with a network error
- **THEN** it says the compiler needs the internet the first time and to connect and try again

#### Scenario: Test hangs
- **WHEN** the test runs longer than ten minutes
- **THEN** it is stopped and the user is told to check the connection and press Test again
