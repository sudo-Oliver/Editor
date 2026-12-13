# build-setup Specification

## Purpose
The first-run setup, which gets a fresh Mac or Windows PC to a working LaTeX and or Typst, first time, with clear sizes, progress and a test compile, and which handles other TeX already on the computer without surprises.

## Requirements

### Requirement: Nothing installs without being chosen
The system SHALL install only the languages the user picks (LaTeX, Typst or both) and SHALL show what will be installed, its download size and its disk size, before anything happens, with a plain statement that nothing happens until the user clicks Install. Skipping the setup SHALL be possible from the welcome step.

#### Scenario: Only Typst picked
- **WHEN** the user picks Typst only
- **THEN** no LaTeX is downloaded

#### Scenario: Already set up
- **WHEN** everything picked is already installed
- **THEN** the setup skips to the test step and the language shows "Already set up"

#### Scenario: Skip
- **WHEN** the user presses Escape on the welcome step
- **THEN** the setup ends without a guided result and nothing is installed

### Requirement: The complete TeX is recommended, the choice is the user's
The system SHALL recommend MacTeX on the Mac and TeX Live on Windows, and SHALL offer instead Tectonic (about 20 MB, fetches each package on first use), or, when another TeX works already, keeping it. Each choice other than the complete TeX SHALL carry a warning that documents which use missing packages can fail to compile.

#### Scenario: Fresh machine
- **WHEN** the user picks LaTeX and no TeX exists
- **THEN** the complete TeX is preselected as recommended, with the size of its download shown

#### Scenario: BasicTeX already works
- **WHEN** BasicTeX is found and no complete TeX is there
- **THEN** the setup says LaTeX works but is not complete, recommends switching, and offers "Keep BasicTeX" with the warning that some documents will not compile

#### Scenario: Complete TeX present
- **WHEN** MacTeX or TeX Live is already installed
- **THEN** the LaTeX choice is marked "Already set up" and no TeX choice is asked

### Requirement: Other TeX is listed and treated as the user agreed
The system SHALL list other LaTeX found on the computer, each with what happens to it, with no process started to find them. BasicTeX (its folders, its TeX Distributions entry, its Homebrew cask folder and its installer receipts) SHALL be removed only when MacTeX is chosen, in the same password dialog right before MacTeX installs, and the setup SHALL say so first. An unfinished MacTeX or TeX Live SHALL be installed again over. TinyTeX, MacPorts, Homebrew TeX and MiKTeX SHALL stay untouched.

#### Scenario: BasicTeX and MacTeX
- **WHEN** the user chooses MacTeX and BasicTeX is installed
- **THEN** the prompt says Editor will replace BasicTeX with MacTeX, and BasicTeX's folders go first with the install, each path quoted

#### Scenario: MiKTeX on Windows
- **WHEN** MiKTeX is installed and TeX Live is chosen
- **THEN** the setup says MiKTeX stays for the user's other programs and Editor uses TeX Live

#### Scenario: Half-installed MacTeX
- **WHEN** a year folder under `/usr/local/texlive` has no complete MacTeX in it
- **THEN** it is listed as incomplete and MacTeX is installed again over it

### Requirement: Windows installs without an administrator
The system SHALL install everything on Windows for the user alone, with no password, and the app SHALL install the compilers itself. On a Mac without Homebrew, the app's own folder SHALL be the way and Homebrew or Apple's developer tools SHALL not be installed unless the user chose Homebrew.

#### Scenario: Fresh Mac, no Homebrew
- **WHEN** the user installs Typst on a Mac without Homebrew
- **THEN** Typst is downloaded into the app's own folder and no Homebrew is installed

#### Scenario: Fresh PC
- **WHEN** the user installs TeX Live on Windows
- **THEN** no administrator prompt appears

### Requirement: Progress is visible and big installs run last
The system SHALL show each running install with what it does, how far it is, and for downloads the time left once the speed is known, and SHALL put the complete TeX alone, since it is one long download. Smaller installs SHALL come first so that something works soon. The setup SHALL move on by itself when everything is installed.

#### Scenario: Compact and complete together
- **WHEN** Typst and MacTeX are both chosen
- **THEN** Typst is installed first, and the setup reaches the test step when both are done

#### Scenario: Cancel
- **WHEN** the user cancels a running install
- **THEN** the install stops and Escape is ignored while it runs

### Requirement: A test compile gates "all set"
The system SHALL compile a test document in each chosen language at the end, show "Testing...", then "Works" or "Did not work" with the reason, and SHALL let the user test again, install again or report the problem. When Tectonic works while the complete TeX still downloads, the setup SHALL say so and that the complete one takes over on its own.

#### Scenario: Test passes
- **WHEN** the test document becomes a PDF
- **THEN** the language shows as working and the user can open the welcome document

#### Scenario: Test fails
- **WHEN** the test document does not compile
- **THEN** the reason and what helps are shown, with "Test again", "Install it again" and a report button

#### Scenario: Complete TeX still downloading
- **WHEN** the quick compiler passed and MacTeX is not finished
- **THEN** the step says "Almost there" and that the complete LaTeX takes over once it is there

### Requirement: A manual path says where each file goes
The system SHALL offer a manual way for every download that names the file, links to its download page, and says exactly which folder to drag it into, with buttons to open that folder and copy its path. It SHALL notice dropped files by itself every two seconds, check them, make them work, and show "Found, ready" or "Waiting for the file".

#### Scenario: Manual Typst
- **WHEN** the user picks the manual way and drops the Typst download in the shown folder, packed or unpacked
- **THEN** the setup verifies it, unpacks it into place and shows it as ready

#### Scenario: Manual MacTeX with BasicTeX
- **WHEN** BasicTeX is installed
- **THEN** the steps tell the user to remove it first, naming the folder and how to move it to the Trash

### Requirement: The setup can be opened again
The system SHALL let the user open the setup again from the project hub, starting at the language choice, to add a language.

#### Scenario: Add Typst later
- **WHEN** the user opens the setup again
- **THEN** it starts at "What do you write?" with ready languages marked
