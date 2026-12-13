# core-settings-look Specification

## Purpose
User settings, themes and paper mode, and the tour that doubles as "what's new".

## Requirements

### Requirement: Settings always load
The system SHALL start with defaults when the settings file is missing, partial or broken, SHALL keep a copy of a broken file before anything saves over it, and SHALL save settings atomically.

#### Scenario: Missing or broken
- **WHEN** the file is missing or is not valid TOML
- **THEN** all settings take their defaults

#### Scenario: Broken file is kept
- **WHEN** the file exists but cannot be read or parsed
- **THEN** it is copied to `settings.toml.broken-<unix seconds>` beside it, never over an earlier copy, before the next save, and the status line tells the user once where the copy is

#### Scenario: Partial file
- **WHEN** the file sets only some keys, such as one from an older version
- **THEN** the others keep their defaults

#### Scenario: Round trip
- **WHEN** settings are saved and the app restarts
- **THEN** every value is the same, and the folder is created if missing

### Requirement: Defaults
The system SHALL ship with these defaults: Vim mode off, smooth cursor on, suggestions on, package hints on, breadcrumbs on, tabs on, paper mode off, compile while typing off, git background sync on, add-on agent bridge off.

#### Scenario: Fresh install
- **WHEN** no settings exist
- **THEN** those values apply

### Requirement: Paper mode
The system SHALL offer a paper mode with a still grain texture, ink-like text and a monochrome look, in light or dark, with optional ruled lines.

#### Scenario: Paper over theme
- **WHEN** paper mode is on
- **THEN** its colors apply over the chosen theme, and the theme returns when paper mode is off

#### Scenario: Ruled lines and dark
- **WHEN** ruled lines or dark paper are chosen without paper mode
- **THEN** they have no effect

#### Scenario: Grain
- **WHEN** the grain is drawn
- **THEN** it is faint and the same on every draw

#### Scenario: Fonts
- **WHEN** no font is chosen
- **THEN** the default of the mode is used and a chosen editor font, UI font or size overrides it

### Requirement: Themes
The system SHALL use the built-in theme unless the user picks a Neovim colorscheme.

#### Scenario: Chosen theme
- **WHEN** a Neovim colorscheme is chosen
- **THEN** the editor takes its colors

### Requirement: Tour and what's new
The system SHALL run a tour of the window once and, after an update, offer only the steps the user has not seen.

#### Scenario: First release steps
- **WHEN** the seen list is empty
- **THEN** the steps of the first release count as known, and only newer steps are news

#### Scenario: After an update
- **WHEN** unseen steps exist
- **THEN** a bar says the editor has N new things with No, thanks and Show me, and Show me runs only the unseen steps

#### Scenario: Help menu
- **WHEN** the user opens Help > What's new
- **THEN** the news steps run at any time

#### Scenario: Add-on steps
- **WHEN** a step needs add-ons and the build has none
- **THEN** it is not shown

#### Scenario: Tour layout
- **WHEN** the tour lights a part of the window
- **THEN** the layout does not change, the highlight stays inside the window and steps stop at both ends
