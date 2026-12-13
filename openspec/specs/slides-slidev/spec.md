# slides-slidev Specification

## Purpose
Build Markdown decks with Slidev's own export, map the PDF's pages to slides, and say clearly what is missing when Slidev cannot run.

## Requirements

### Requirement: A Slidev deck is exported by Slidev's command line
The system SHALL build a Slidev deck with `slidev export` to a PDF in the `.build` folder with a table of contents (bookmarks) and a 60 second timeout, one page per click step (`--with-clicks`). It SHALL use the project's own `node_modules/@slidev/cli` first (searching upward from the deck) and a global `slidev` second. When Chrome, Edge or Chromium is installed it SHALL pass it to Slidev so no browser is downloaded.

#### Scenario: Clicks become pages
- **WHEN** a slide has four click steps
- **THEN** the PDF has four pages for that slide

#### Scenario: Handout of a Slidev deck
- **WHEN** a handout is built
- **THEN** the export has one page per slide (no `--with-clicks`)

### Requirement: Missing tools are named, never silent
The system SHALL fail a Slidev build, with a message, when Node.js is not found ("Slidev needs Node.js 22 or newer, from nodejs.org."), when Slidev is not installed in the project ("Slidev is not installed in this project yet. npm puts it into the folder node_modules, about 550 MB."), and when Playwright is missing ("Slidev needs playwright-chromium to make a PDF of the slides."). The editor SHALL offer a button that runs npm in the deck's folder to install Slidev.

#### Scenario: No Node
- **WHEN** Node.js is not installed and a Slidev deck is built
- **THEN** the build fails with the Node.js message and starts no process

### Requirement: Slide structure follows Slidev's parser
The system SHALL split slides at `---` lines outside code (and outside the headmatter), skip slides with `hide: true`, follow `src:` imports (including import ranges such as `2`, `1,3-4`, `5-`, `all`, `none`), read frontmatter as a ```yaml block or between `---` lines, and treat an HTML comment that ends a slide as that slide's speaker notes. A half-typed comment SHALL NOT become a note.

#### Scenario: Hidden slide
- **WHEN** the second slide has `hide: true`
- **THEN** it is not counted as a slide and has no page

#### Scenario: Import range
- **WHEN** a slide imports another file with `src: ./part.md#2,4-`
- **THEN** the slides 2 and 4 to the end of that file appear in that place

### Requirement: Pages map to slides through bookmarks
The system SHALL map each PDF page to its slide using the PDF's bookmarks (one per titled slide, pointing to the slide's last step). When the number of bookmarks differs from the number of titled slides it SHALL map one page per slide. Source and PDF SHALL be linked both ways through this map instead of SyncTeX: a source line goes to its slide's first page (last step in slide view), and a click on a page goes to the slide's content line.

#### Scenario: Click on the PDF
- **WHEN** the user Cmd/Ctrl+clicks a page of a Slidev PDF
- **THEN** the editor opens the slide's file at the slide's first content line

### Requirement: Slide errors are placed in the source
The system SHALL report a slide that does not compile as an error at the line inside the slide's file where it failed, or at the slide's start when the reported line is outside the slide. An unknown layout SHALL be a warning naming the layout.

#### Scenario: Unclosed tag
- **WHEN** a slide has `<div class="broken"` and Slidev reports "Element is missing end tag."
- **THEN** one error with that message appears at the line of the broken tag in the user's deck
