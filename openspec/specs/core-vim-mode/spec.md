# core-vim-mode Specification

## Purpose
The optional Vim mode and user mappings, following an NvChad-like setup. It is off by default.

## Requirements

### Requirement: Off by default
The system SHALL have Vim mode off unless the user turns it on in the settings.

#### Scenario: No or broken settings
- **WHEN** the settings file is missing or broken
- **THEN** Vim mode is off

#### Scenario: Normal mode text
- **WHEN** Vim mode is in normal mode
- **THEN** typed characters do not insert text and unknown keys do nothing

### Requirement: Motions and operators
The system SHALL support the usual Vim motions, counts, operators, text objects and visual modes.

#### Scenario: Motions
- **WHEN** the user moves with h, j, k, l, w, b, e, `$`, gg, G, f, t, paragraph and bracket motions
- **THEN** the cursor moves as in Vim, keeping the column across lines and staying on the last character of a line

#### Scenario: Line wrap
- **WHEN** h or l reaches a line's edge
- **THEN** the cursor wraps to the neighbouring line

#### Scenario: Operators
- **WHEN** the user runs `dd`, `dw`, `cw`, `yy`, `p`, `x`, `r`, `J` or the indent operators with counts or text objects
- **THEN** the text changes as in Vim, and a missing text object changes nothing

#### Scenario: Dot repeat
- **WHEN** the user presses `.`
- **THEN** the last change repeats, with a new count if given; motions, undo and yanks are not repeated

#### Scenario: Registers and clipboard
- **WHEN** the user yanks or puts
- **THEN** the system clipboard is used, and text from other programs can be put

### Requirement: Undo in Vim mode
The system SHALL undo one insert session or one command at a time.

#### Scenario: Insert session
- **WHEN** the user inserts several lines in one insert session and presses `u`
- **THEN** the whole session is undone and `Ctrl+R` redoes it

#### Scenario: Separate commands
- **WHEN** the user runs `dd` twice and presses `u`
- **THEN** one deletion is undone and no selection is left

### Requirement: Search and commands
The system SHALL provide literal search and the colon commands for saving and closing.

#### Scenario: Search
- **WHEN** the user searches with `/` or `?`
- **THEN** the match is literal with smartcase, wraps around, moves while typing and Esc returns to the start; `n` and `N` repeat; a missing pattern is reported

#### Scenario: Write and quit
- **WHEN** the user enters `:w`, `:q`, `:q!`, `:wq` or `:x`
- **THEN** save, close, close without saving, or save and close happen, and `:3` goes to line 3 or the last line

### Requirement: User mappings
The system SHALL read mappings from a `vimrc` file in the data directory like a vimrc.

#### Scenario: Mapping modes
- **WHEN** the file has `nnoremap`, `inoremap`, `map` or `noremap` lines
- **THEN** mappings belong to their mode, `map` maps again and `noremap` does not, and an endless mapping runs nothing

#### Scenario: Leader
- **WHEN** the file sets the leader, also by name such as space
- **THEN** leader mappings use it, pending keys are shown and Esc cancels

#### Scenario: jk to leave insert
- **WHEN** `inoremap jk <Esc>` is set and the user types `jk`
- **THEN** insert mode ends without leaving the typed keys, and a lone `j` stays text

#### Scenario: Waiting keys
- **WHEN** a key may start a longer mapping
- **THEN** it waits and runs after a timeout if nothing follows
