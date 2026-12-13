# slides-presenting Specification

## Purpose
Show a deck full screen with keys that work without a mouse: turning, jumping, blanking, overview, laser, and resuming where the last talk ended.

## Requirements

### Requirement: Presenting needs a PDF and shows every slide
The system SHALL start presenting (F5) only when a PDF exists, otherwise say "No PDF to present yet. Compile first." and change nothing. A frame preview SHALL be replaced by a build of the whole deck first. Presenting SHALL go full screen on one screen when there is only one, keep the computer awake, and Escape SHALL end it and restore the previous window and zoom. F5 SHALL work on any PDF.

#### Scenario: No PDF
- **WHEN** F5 is pressed before the first build
- **THEN** the status says "No PDF to present yet. Compile first."

#### Scenario: One screen
- **WHEN** F5 is pressed and only one display is connected
- **THEN** the main window goes full screen with one fitted slide, and Escape returns

### Requirement: Talk keys
The system SHALL, while presenting, handle: next page with j, space, Down, Right, PageDown, a click on the slide or a scroll; previous with k, Shift+Space, Up, Left, PageUp; Home and End for the first and last page; digits then Enter to jump to a slide by its slide number; Backspace to correct the digits; G or Tab for the overview; B or "." for a black screen; W or "," for a white screen; L for the laser pointer; T to reset the timer; + and - for the countdown; S to swap screens; Escape to leave. Escape SHALL first close the overview or clear typed digits and only then end the talk.

#### Scenario: Jump by number
- **WHEN** the user types 7 then Enter and the deck's slide 7 has three overlay steps
- **THEN** the talk shows the first page of slide 7, not page 7

#### Scenario: Escape closes the overview first
- **WHEN** the overview is open and Escape is pressed
- **THEN** only the overview closes; a second Escape ends the talk

#### Scenario: Wheel turns pages once per gesture
- **WHEN** the user scrolls the wheel by at least the turn threshold
- **THEN** one page turns and further scroll within a short pause is ignored

### Requirement: Overlay steps are pages, slides are frames
The system SHALL turn one PDF page at a time, so every overlay step shows in turn, and SHALL number slides by frame: the pages of one frame are one slide, shown as "Slide n of N" with "Step i of k" when a frame has several steps. A page of unknown frame SHALL be a slide of its own.

#### Scenario: Frame with two steps
- **WHEN** pages 2 and 3 belong to one Beamer frame
- **THEN** both show as "Slide 2" with "Step 1 of 2" and "Step 2 of 2"

### Requirement: Blank screens and laser pointer
The system SHALL blank the audience's screen black or white with B or W and show the state on the speaker's side ("Black screen", "White screen"), and a second press of the same key SHALL restore the slide. The laser pointer (L) SHALL show a red dot on the slide where the mouse is, on every screen of the talk, and SHALL vanish when the mouse leaves the slide or the mode is turned off.

#### Scenario: Toggle black
- **WHEN** B is pressed twice
- **THEN** the screen is black after the first press and shows the slide again after the second

### Requirement: Links work while presenting, and clicks turn the slide
The system SHALL follow an internal link under the mouse (for example `\hyperlink` to a backup slide) when the click is released on it, and otherwise turn to the next page. Presenting SHALL NOT select text. The overview SHALL show a grid of slide thumbnails and a click or Enter on a cell goes to that slide.

#### Scenario: Link to a backup slide
- **WHEN** a click lands on a `\hyperlink` in a slide
- **THEN** the talk goes to the target page and does not turn forward

### Requirement: A talk resumes where it ended
The system SHALL remember, per document (at most 200, newest first, in `talks.json` in the app's data folder), the slide a talk ended on and its countdown. When the same document is presented again at a slide after the first, the talk SHALL start there and say "Resumed at slide N. Home goes to the first slide." Older files that stored only the slide SHALL still be read.

#### Scenario: Present again
- **WHEN** a talk ended on slide 12 and F5 is pressed again for the same deck
- **THEN** the talk opens at slide 12 with the resume message
