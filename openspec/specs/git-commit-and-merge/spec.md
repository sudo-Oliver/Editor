# git-commit-and-merge Specification

## Purpose
The git panel's everyday actions: status, staging, commit, push, pull and conflicts. They must keep the user's work safe: files are saved first, a failed push keeps the commit, and a merge never ends with conflict markers committed.

## Requirements

### Requirement: Status is read without side effects
The system SHALL show per file the staged and unstaged state, renames with the old path, untracked and conflicted files, and branch, ahead and behind counts, including an unborn branch and a detached head. Paths with spaces or line breaks SHALL be read correctly.

#### Scenario: Conflict
- **WHEN** a merge stops at a file
- **THEN** the file shows as conflicted

#### Scenario: Subfolder project
- **WHEN** the project folder lies inside a repository
- **THEN** the repository is found and paths start at the repository root

### Requirement: Open documents are saved before git acts
The system SHALL save all open documents before commit, pull, finish merge and checkpoint, and SHALL not run the action when saving failed.

#### Scenario: Unsaved edit committed
- **WHEN** the user commits with an unsaved edit in an open file
- **THEN** the file is saved first and the commit contains the edit

### Requirement: Commit stages everything only when nothing is staged
The system SHALL commit what is staged, and when nothing is staged SHALL stage all changes first. The message SHALL be the typed one or else the suggestion; with neither, commit SHALL be unavailable, as it is while busy, during a merge or with no changes.

#### Scenario: Nothing staged
- **WHEN** the user commits with no staged files and a message
- **THEN** every change is staged and committed

#### Scenario: Some staged
- **WHEN** some files are staged
- **THEN** only the staged files are committed

#### Scenario: Empty message with suggestion
- **WHEN** the message box is empty and the panel shows a suggestion such as "Update Introduction"
- **THEN** the suggestion is used as the message

### Requirement: The commit message suggestion names the work
The system SHALL suggest a message from the changed sections first ("Update Introduction", "Update A and 2 more sections"), then from new files ("Add frog.jpg") and changed files ("Update main.tex and sample.bib"), and none when there is nothing changed.

#### Scenario: Many sections
- **WHEN** three sections changed
- **THEN** the suggestion is "Update A and 2 more sections"

### Requirement: A failed push keeps the commit
The system SHALL, for "commit and push", keep the commit when the push fails and say "Committed. The push failed: ...", and a rejected push SHALL say that the remote has commits that are not here yet and to pull first. A failed commit SHALL keep the typed message.

#### Scenario: Offline push
- **WHEN** commit and push runs without a connection
- **THEN** the commit exists locally and the panel shows the push error

#### Scenario: Commit fails
- **WHEN** git refuses the commit (for example no identity)
- **THEN** the message box keeps its text and git's own words are shown

### Requirement: First push sets the upstream safely
The system SHALL push to the existing upstream, or on the first push to the only remote or to `origin` with the upstream set, and SHALL refuse with an explanation when there is no remote or several remotes without `origin`.

#### Scenario: No remote
- **WHEN** the repository has no remote
- **THEN** push answers that it has none and how to add one

### Requirement: Pull merges, and conflicts wait for the user
The system SHALL pull with a merge that never rebases and never opens an editor, and when it stops at conflicts SHALL list the files and keep the merge open. The panel SHALL offer abort and finish. Finish SHALL refuse while any conflicted file still contains conflict markers, naming the files, and otherwise SHALL stage the solved files and record the merge.

#### Scenario: Conflict
- **WHEN** both sides changed the same line
- **THEN** the pull reports the conflicted files and the merge stays open

#### Scenario: Finish with markers left
- **WHEN** the user finishes while a file still has `<<<<<<<`
- **THEN** it answers "Conflicts are left in <file>." and records nothing

#### Scenario: Abort
- **WHEN** the user aborts the merge
- **THEN** the repository returns to its state before the pull

### Requirement: Fast-forward pulls say when branches diverged
The system SHALL, for a pull that only fast-forwards, answer "The branch and its upstream have diverged. Pull to merge them." when both sides have commits.

#### Scenario: Diverged
- **WHEN** a fast-forward-only pull finds both sides with new commits
- **THEN** the divergence message is shown and nothing changes

### Requirement: Branch names cannot be options
The system SHALL refuse a branch name that is empty or starts with `-`, and switching branches SHALL keep uncommitted changes safe.

#### Scenario: Dash name
- **WHEN** a user creates a branch called `-f`
- **THEN** it is refused as not a valid branch name

### Requirement: Paths are taken literally
The system SHALL treat file names in stage and unstage as literal paths, not patterns.

#### Scenario: Name with special characters
- **WHEN** a file is named `*.tex`
- **THEN** staging it stages that file only

### Requirement: Git is found without triggering installs
The system SHALL not start macOS's `/usr/bin/git` stub unless the developer tools are installed, and SHALL offer to install git itself instead.

#### Scenario: Fresh Mac
- **WHEN** only the macOS git stub exists
- **THEN** the panel offers to install git and no system dialog opens by surprise
