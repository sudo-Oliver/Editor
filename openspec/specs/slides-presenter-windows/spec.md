# slides-presenter-windows Specification

## Purpose
Present on two screens, with the audience on one and the speaker's view with notes, the next slide and timers on the other, and rehearse the same view on one screen.

## Requirements

### Requirement: Two displays make two windows
The system SHALL, when presenting with at least two displays, open a borderless audience window full screen on one display and the presenter window on the editor's display, in front with the keys. With the slides setting set to "this screen" only, it SHALL present on one screen as with one display. When the screen chosen in the settings is not connected, the status SHALL say "The screen chosen for the slides is not connected. They show on another screen." and the slides SHALL go to another screen.

#### Scenario: Automatic choice
- **WHEN** two displays are connected, one built in and one external, and no screen is chosen
- **THEN** the audience gets the external display and the presenter view the editor's display

#### Scenario: Slides on the editor's own screen
- **WHEN** the chosen audience display is the one the editor is on
- **THEN** the presenter view moves to the computer's own screen, or another display if there is none

#### Scenario: Window cannot open
- **WHEN** the second window fails to open
- **THEN** the already opened one is closed, the status says "Cannot open the second screen: ..." and the talk does not start

### Requirement: The presenter view shows what the speaker needs
The system SHALL show in the presenter window: the current slide, the next slide ("End of the slides" after the last), the notes, the clock, the time spoken, "Slide n of N" and the step, chips for black screen, white screen and laser, and the key help line. Only the presenter window SHALL show the countdown; the audience window SHALL show only the slide. Both windows SHALL show the same slide and turning on either SHALL turn both.

#### Scenario: Turn on the presenter window
- **WHEN** the speaker presses Space in the presenter window
- **THEN** the audience screen turns to the same page and the next slide preview advances

### Requirement: Countdown and timer
The system SHALL let the speaker add or remove five minutes of countdown with + and - (or the buttons, at most 600 minutes, off at zero) and reset the elapsed timer with T or "Reset timer". The countdown SHALL read "Left m:ss" and turn amber at five minutes or less and red once the time is over ("Over m:ss"). The countdown SHALL be remembered per document. The presenter window SHALL redraw once a second and only while the talk lasts.

#### Scenario: Time is over
- **WHEN** a 20 minute countdown has run for 21 minutes and 5 seconds
- **THEN** it reads "Over 1:05" in the error color

### Requirement: Notes come from the source
The system SHALL take speaker notes from the source: for Beamer, the `\note{...}` arguments (also `\note<2>{}` and `\note[item]{}`) inside a frame and between it and the next frame, with comments ignored, commands removed, `\item` as dash lines and `\\` as a line break; for Typst, `#note[...]`, `#speaker-note[...]` and `#pdfpc.speaker-note(...)` of the n-th slide; for Slidev, the final HTML comment of each slide. With no notes the panel SHALL say "No notes for this slide." When Beamer's notes-on-second-screen option makes pages at least 2.2 times wider than high, the audience SHALL see the left half and the presenter the right half as the notes.

#### Scenario: Notes after a frame
- **WHEN** a `\note{Then the \emph{story}}` follows `\end{frame}` before the next frame
- **THEN** it is shown as "Then the story" with the frame it follows

#### Scenario: Notes beside the slide
- **WHEN** a page is 728 by 273 points
- **THEN** it is a notes page: the audience shows its left half, the presenter's notes panel its right half

### Requirement: Swap, end and rebuild during a talk
The system SHALL swap what the two windows show with S or "Swap screens", end both windows with Escape or "End presentation" (remembering the slide and returning the main window's PDF to it), and end the talk when either window is closed. A new build of the deck during a talk SHALL reload every view and its notes without leaving the current slide.

#### Scenario: Window closed by the system
- **WHEN** the speaker closes the audience window
- **THEN** both windows close, the slide is remembered, and the editor shows that page
