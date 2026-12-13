# pdf-panel Specification

## Purpose
Show the built PDF next to the editor: smooth rendering of long documents, text selection and copy, working and safe links, back/forward history, dark paper, and a slide view for decks.

## Requirements

### Requirement: Links open only harmless targets
The system SHALL follow a link in a PDF only when it is an internal destination, or a URI whose scheme is `http`, `https` or `mailto` (compared case-insensitively). A URI with any other scheme (for example `file:` or `javascript:`) or none SHALL NOT be opened, and the status SHALL say "Not opening the link ...".

#### Scenario: Web link
- **WHEN** the user clicks a `https://example.org` link in the PDF
- **THEN** the system opens it in the browser

#### Scenario: Hostile link
- **WHEN** the user clicks a link to `file:///etc/passwd`
- **THEN** nothing opens and the status says "Not opening the link file:///etc/passwd"

### Requirement: Internal links scroll, flash and can be undone
The system SHALL scroll smoothly (about 180 ms) to the target of an internal link, flash the target when it has a position, and record the position before the jump so the user can go back (Cmd/Ctrl+[ or Alt+Left, or the mouse's back button) and forward again (Cmd/Ctrl+], Alt+Right). Following a new link SHALL clear the forward history. The history SHALL hold at most 100 positions, and a position past the end of a rebuilt, shorter PDF SHALL go to the last page.

#### Scenario: Follow a citation and return
- **WHEN** the user clicks `[42]` in the text and then presses Cmd+[
- **THEN** the PDF returns to where the click happened

#### Scenario: Link click is not a drag
- **WHEN** the mouse moves more than a few pixels between press and release
- **THEN** the link is not followed

### Requirement: Text can be selected and copied
The system SHALL let the user select PDF text by dragging, across rows and across pages, and copy it with Cmd/Ctrl+C. Copied text SHALL keep line breaks, join lines split by an end-of-line hyphen, join pages with a line break, drop characters the PDF generated, and leave out pages whose text is not loaded. Page text and links SHALL be extracted only when the mouse comes over a page, never while scrolling.

#### Scenario: Backward drag
- **WHEN** the user drags from the end of a sentence to its start
- **THEN** the same characters are selected as in a forward drag

#### Scenario: Scrolling through a long document
- **WHEN** the user scrolls past hundreds of pages without the pointer resting on one
- **THEN** no text extraction runs

### Requirement: Rendering is lazy and bounded
The system SHALL render only the pages in view at the size they are drawn (at most 8000 px wide), drop the images of pages that scrolled out of view (keeping a few near it), cancel outdated render work when the view changes, and keep zoom between 10 % and 800 %. The PDF engine SHALL run on one background thread; the UI thread SHALL only use finished data. The system SHALL NOT repaint when nothing changed, and an idle panel SHALL use no CPU.

#### Scenario: Fast scrolling
- **WHEN** the user scrolls quickly past many pages
- **THEN** pages that are no longer in view are not rendered

#### Scenario: PDF engine missing
- **WHEN** the PDFium library cannot load
- **THEN** the panel shows a message that the PDF viewer is missing instead of a blank panel

### Requirement: Dark paper keeps colors and images
The system SHALL draw pages in the theme's paper and ink colors when the PDF is inverted or the paper is dark: white becomes the paper color, black the ink color, colored strokes keep their hue, and pixels of embedded images SHALL stay as they are.

#### Scenario: Plot in a dark page
- **WHEN** a page with a photo is drawn dark
- **THEN** the photo is unchanged and the white around it turns to the paper color

### Requirement: A rebuilt PDF is handled safely
The system SHALL clamp a slide or history position that no longer exists after a rebuild to the last page, and keep showing the last good PDF while a build fails. A PDF of another document SHALL NOT stay on screen when the user switches to a file with its own PDF.

#### Scenario: Failed build
- **WHEN** a build fails after an earlier success
- **THEN** the earlier PDF stays on screen

#### Scenario: Shorter deck
- **WHEN** a slide view is on slide 6 and the rebuilt deck has 3 pages
- **THEN** the view shows page 3 and the toolbar never reads "6 / 3"

### Requirement: Decks show one fitted slide at a time
The system SHALL show a deck's PDF in slide view: one page, fitted whole and centered, turned with the cursor and the wheel, instead of a scrolling page list. A toolbar toggle SHALL switch between slide view and scrolling, per session. When the cursor is in a Beamer frame the view SHALL show the frame's last overlay page, the complete slide. Leaving slide view SHALL restore the earlier zoom at the slide on screen.

#### Scenario: Frame with overlays
- **WHEN** the cursor is in a frame with three overlay steps and slide view is on
- **THEN** the panel shows the third page of that frame
