# collab-review-suggestions Specification

## Purpose
Suggestions, comments and review by file: how tracked edits stay recoverable, how a reviewer works offline with a `.review` file, and where the review state is kept.

## Requirements

### Requirement: Tracked deletions are struck, not removed
The system SHALL, when a person's edits are tracked, keep deleted text in the shared text as a struck-through suggestion and put it back in the editor, and SHALL keep a replacement as struck old text followed by the new text. A person deleting text they themselves suggested and not yet decided SHALL remove it for good.

#### Scenario: Deleting tracked text
- **WHEN** a tracked editor deletes " Welt" from "Hallo Welt"
- **THEN** the shared text still reads "Hallo Welt" with the deleted part as a deletion suggestion

#### Scenario: Replacing
- **WHEN** "Welt" is replaced by "Erde" under tracking
- **THEN** the shared text holds "WeltErde" with "Welt" struck and "Erde" inserted

#### Scenario: Deleting one's own suggestion
- **WHEN** a person deletes a character they just typed as a suggestion
- **THEN** it disappears without leaving a deletion to review

### Requirement: Only editors and authors decide
The system SHALL let only the host of a session, or the author of a review by file, accept or reject suggestions, and SHALL turn a rejected deletion into text that stays as it is. Accepting or rejecting all suggestions of one author SHALL be available.

#### Scenario: Accept all of one reviewer
- **WHEN** the host accepts all suggestions of "Eve"
- **THEN** each of Eve's suggestions is accepted and others stay open

#### Scenario: Reviewer tries to decide
- **WHEN** a reviewer triggers accept
- **THEN** nothing changes

### Requirement: Comments follow their text
The system SHALL anchor comments to a range of text so that they move with the text on every editor, SHALL support replies, resolving and deleting.

#### Scenario: Text inserted before a comment
- **WHEN** someone inserts text before a commented range
- **THEN** the comment points to the same words on every editor

### Requirement: Send a project for review as a file
The system SHALL, for "send for review", write a `.review` request file holding the whole project (text files and pictures within the size limits), its name, the author's name, the time and the state vector, and SHALL start a review in the author's project. It SHALL refuse to start while a session or another review is running.

#### Scenario: Request file
- **WHEN** the author sends the project for review
- **THEN** a `<project>.review` file is saved and the status says to send it to the reviewers

#### Scenario: Busy
- **WHEN** a live session is running
- **THEN** sending for review is refused

### Requirement: The reviewer works offline and sends back only what they added
The system SHALL open a request file into a fresh folder named "<project> (review)" (never over an existing one) with the role Reviewer, where all edits are suggestions. "Send review back" SHALL write a response file that holds only the changes since the request's state vector.

#### Scenario: Review round trip
- **WHEN** a reviewer suggests and comments, and the author meanwhile keeps writing and imports the response
- **THEN** the author's new text is kept, the suggestions and comments appear, and accepting them gives the combined text

#### Scenario: Wrong direction
- **WHEN** the author is asked to send a review back, or a request file is imported as an answer
- **THEN** the system says only a reviewer sends back, or that this is a request and not an answer

### Requirement: Imported reviews may only suggest and comment
The system SHALL check an imported response on a copy of the project first, SHALL refuse a response that changes text outside suggestions or removes a file with a message naming the author, and SHALL leave the project untouched when it refuses.

#### Scenario: Direct edit in the response
- **WHEN** a response file edits the text directly
- **THEN** the import is refused with "The review from <author> was not imported" and the project is unchanged

#### Scenario: Not a review file
- **WHEN** a file without the review header or with a damaged header is opened
- **THEN** it is rejected as not a review file

### Requirement: Review state survives the editor
The system SHALL keep the state of a review by file in the project's hidden `.editor` folder as `review.ydoc` and `review.json`, saved about 2 seconds after the last change, SHALL pick the review up again when the project opens, and SHALL leave `.editor` out of what is shared or sent. On pickup it SHALL catch up with edits made to the files outside the editor and keep comment anchors in place.

#### Scenario: Reopen
- **WHEN** a project with a review is opened again
- **THEN** the status says it is in review with the number of suggestions and comments

#### Scenario: File changed outside
- **WHEN** another program prepended text to a reviewed file while the editor was closed
- **THEN** comments still point at the same words

#### Scenario: Damaged state
- **WHEN** the state files cannot be read
- **THEN** the status says the review of this project cannot be read and no review starts

### Requirement: Ending a review asks first
The system SHALL ask before ending a review, telling how many open suggestions and comments go away and that the text stays as it is, and on confirmation SHALL delete the review state files.

#### Scenario: Cancel
- **WHEN** the user picks Cancel in the prompt
- **THEN** the review and its files stay
