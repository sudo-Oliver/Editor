# Testing on a Windows PC

Before a release, every step here must work on a real 64-bit Windows 10 or
11 PC. Best on a user account that has never had Editor, LaTeX or Typst.
Anything that goes wrong: Help > Report a problem, in the app itself.

## Get the installer

GitHub > Actions > Windows preview > Run workflow, on the branch to test.
When it is done, download `Editor-windows-setup` from the run and unpack it.

## 1. Install

- [ ] Open the installer. SmartScreen warns: More info > Run anyway works.
- [ ] No administrator password is asked for.
- [ ] Editor is in the Start menu with the pencil icon; the taskbar shows the same icon.
- [ ] `editor .` in a new terminal opens that folder.

## 2. The window

- [ ] The title bar has minimize, maximize and close; all three work.
- [ ] Resting the pointer on maximize shows the snap layouts (Windows 11).
- [ ] Double click on the bar maximizes and restores; dragging the bar moves the window.
- [ ] Focus mode keeps the three buttons at the top right.
- [ ] Code looks like on the Mac (DejaVu Sans Mono); no console window ever flashes up.

## 3. Setup, without anything installed

- [ ] LaTeX compact (Tectonic) installs; the test document becomes a PDF (the first one takes 2 to 3 minutes).
- [ ] LaTeX complete (TeX Live) installs without a password, with progress and time left (about an hour, 5 GB); the test document becomes a PDF.
- [ ] With a MiKTeX already installed, the setup still offers TeX Live, and the editor uses TeX Live once it is there.
- [ ] Typst installs and its test document becomes a PDF.
- [ ] Without internet, the test stops with a clear message instead of hanging.

## 4. Writing

- [ ] A project in a folder with spaces and umlauts, such as `C:\Users\<you>\Documents\Übung 1`, compiles.
- [ ] An error shows the error card at the right line; Go to line works.
- [ ] Click in the PDF jumps to the source and back (SyncTeX).
- [ ] A file with Windows line endings keeps them after editing (check in another editor).
- [ ] Markdown preview shows tables and typeset formulas.
- [ ] Export as PDF and as Word (Pandoc) work.

## 5. Files from Explorer

- [ ] Double click on a `.typ` file opens it in Editor.
- [ ] With Editor open behind another window, double click on a `.tex` (Open with > Editor) brings Editor to the front with the file.
- [ ] Right click on a folder > Open in Editor works.

## 6. Live session, with anyone

- [ ] Windows asks once about the network; after Allow, a session from the Mac can be joined with its code.
- [ ] A guest on another network joins with the code at once after it was shared.
- [ ] Typing on either side shows on the other within a moment; cursors and comments come through.

## 6a. Editing

- [ ] Vim mode: AltGr types `\ { } [ ] @`, Ctrl+1/2/3 switch tabs, also in the .bib.
- [ ] `\usep` and `\sec` suggest `\usepackage{}` and `\section{}`; Tab takes them.
- [ ] The logo and the project title open the hub; the bar still moves and maximizes the window.
- [ ] Set up git in the git panel installs git without an administrator.

## 6b. Slides

- [ ] New project > LaTeX slides: the PDF shows one slide that follows the cursor.
- [ ] Play with one screen: full screen, space and arrows turn, Esc ends.
- [ ] Play with a second screen: slides full screen on it, presenter view with notes, clock and timer here; Swap screens and End presentation work; closing either window ends the talk.
- [ ] B, W, L, G and a number plus Enter work on both screens.
- [ ] View > Show the slides on: lists each plugged-in screen by its own name (with HDMI or DisplayPort); "Only this computer's screen" and a chosen screen are kept after a restart; an unplugged choice falls back with a note.
- [ ] The screen stays on and no screen saver starts during a long talk.
- [ ] The slide counter and a typed number count frames, not overlays; the presenter view shows the step within a frame.
- [ ] File > Download > Handout (PDF) saves one page per frame; main.tex is unchanged.
- [ ] New project > Markdown slides with Node.js: Install Slidev, then the PDF shows one page per click and follows the cursor; with Edge or Chrome installed, the PDF uses it (`--executable-path`).
- [ ] A README.md beside a Slidev deck shows the Markdown preview, not slides.
- [ ] F5 presents a deck and a paper; Shift+F5 rehearses on one screen with notes and timer.
- [ ] On two screens, + sets a countdown in the presenter window; the audience screen never shows it; it turns amber at 5:00 and red at 0, and returns at the next talk of the same deck.
- [ ] View > Document type > Text on a deck shows it as a document; Automatic brings slides back; `.editor.toml` gains and loses `[modes]`.
- [ ] Ctrl+Alt+N in a Beamer deck adds a frame after the cursor; Duplicate and Move slide from the Insert menu; Ctrl+Z undoes each in one step.
- [ ] Aspect ratio 4:3 from the palette rebuilds the deck in 4:3.
- [ ] In a paper (article), the palette shows no Slides commands and the Insert menu no slide entries.
- [ ] File > Download > Script (PDF) in the LaTeX lecture template gives an A4 script without overlays.

## 7. Git and the keychain

- [ ] Signing in to GitHub in the git panel works, and the login is still there after a restart (Credential Manager).

## 8. Update and uninstall

- [ ] With a newer release published, the update bar appears; Install replaces Editor and starts it again.
- [ ] Settings > Apps > Editor > Uninstall removes it, the Start menu entry and the `editor` command.

## 9. Add-ons and Zotero (new after v0.1.0)

Build with `cargo run --release -p app --features addons`. For a version not in the catalog yet, `scripts/dev-install.sh` in `editor-zotero` (Git Bash) installs it into `%APPDATA%\Editor\addons`.

- [ ] The Add-ons view lists the catalog; Install downloads the Windows package, asks for consent, and the add-on runs without a console window.
- [ ] Install a newer version while the add-on runs: the old one stops and is replaced, no "access denied".
- [ ] Uninstall removes `%APPDATA%\Editor\addons\editor-zotero` and its `addon-data` folder.
- [ ] With Zotero closed, the `\cite` menu lists the library from `%USERPROFILE%\Zotero\zotero.sqlite` (or the data folder set in Zotero, `prefs.js` in `%APPDATA%\Zotero\Zotero\Profiles`); with Zotero open and its local API on, too.
- [ ] Full-text hits from PDFs show in the picker; Open PDF opens a `file:///C:/...` attachment read-only in a tab.
- [ ] Show in Zotero (picker, hover card, banner) brings Zotero to the item or collection (`zotero://` registered by Zotero's installer).
- [ ] New file > From Zotero links a collection with its subcollections; a change in Zotero reaches the `.bib` within a few seconds; an entry edited in the file stays.
- [ ] Two linked files never hold the same work; no key twice across all `.bib` files.
- [ ] Without Zotero installed: no error, the add-on says Zotero was not found.

## Other LaTeX already installed

- MiKTeX installed, no TeX Live: the setup lists MiKTeX and offers TeX Live
  (recommended), Tectonic and "Keep MiKTeX", with a warning for the last two.
  With TeX Live chosen: it installs, the user `PATH` stays unchanged, and
  TeXstudio still uses MiKTeX. With "Keep MiKTeX": the test compiles and Done
  names MiKTeX.
- TeX Live install stopped halfway (end install-tl in the Task Manager): the
  next setup lists it as not finished and installs it again.
