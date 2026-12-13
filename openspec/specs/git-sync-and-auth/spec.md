# git-sync-and-auth Specification

## Purpose
How the editor's git features start (trusted roots), stay in step with a remote in the background without ever pushing, and sign in to HTTPS remotes without the token leaking into files or URLs.

## Requirements

### Requirement: Git features start only for trusted repositories
The system SHALL start git features (status marks, panel data, background sync) for a project only after the user opened the git panel for that project, which adds its folder to `trusted_git_roots` in the settings. For an untrusted project it SHALL not run git.

#### Scenario: New project
- **WHEN** a project is opened whose root is not in `trusted_git_roots`
- **THEN** no git command runs for it

#### Scenario: Panel opened
- **WHEN** the user opens the git panel for the project
- **THEN** its root is trusted for later sessions and git features start

### Requirement: Git never waits for input
The system SHALL run git with terminal prompts off, no editor, no stdin, and without optional locks, so that reading status leaves the index untouched. Network commands SHALL give up on a connection slower than 1000 bytes per second for 60 seconds and SHALL use batch mode and a 20 second connect timeout for SSH unless the user has configured their own SSH command. On Windows git's own credential window SHALL not open.

#### Scenario: Reading status
- **WHEN** the editor reads the status
- **THEN** the repository's index file is not rewritten

#### Scenario: Dead connection
- **WHEN** a fetch has no usable connection
- **THEN** it ends in an error instead of waiting forever

### Requirement: Background sync fetches and fast-forwards, never pushes
The system SHALL, while the setting `git_background_sync` is on (the default), fetch every 5 minutes for a repository that has an upstream, and fast-forward only when no open document has unsaved changes and the branch has no local commits that the remote lacks. In every other case with new remote commits it SHALL only note "N new commits on the remote. Pull to bring them in." It SHALL never push on its own.

#### Scenario: Clean and behind
- **WHEN** the project is 1 commit behind, nothing is unsaved and nothing is ahead
- **THEN** the commit is pulled and the status says "Pulled 1 new commits."

#### Scenario: Unsaved text
- **WHEN** the project is behind and a document is dirty
- **THEN** the files stay as they are and the panel notes the commit is waiting

#### Scenario: Local commits
- **WHEN** the branch is ahead and behind
- **THEN** nothing is pulled and the user is told to pull to merge

#### Scenario: Setting off
- **WHEN** `git_background_sync` is off
- **THEN** no fetch runs on the timer

### Requirement: Failing sync backs off
The system SHALL double the wait after a failed sync up to 30 minutes and return to 5 minutes after a success. An authentication failure in the background SHALL show only a quiet note in the panel and SHALL not open a dialog.

#### Scenario: Offline
- **WHEN** fetches fail repeatedly
- **THEN** the interval grows 5, 10, 20 and then 30 minutes

#### Scenario: Missing login in the background
- **WHEN** the background fetch needs a login
- **THEN** the panel says to sign in by pushing or pulling once, and no dialog opens

### Requirement: A missing login becomes a sign-in question
The system SHALL turn a failed push, pull or fetch whose message shows a login problem (authentication failed, could not read username or password, invalid credentials, HTTP 401 or 403) into a sign-in request for the host of an HTTPS remote, and SHALL treat the same failure on an SSH remote as an ordinary error.

#### Scenario: Push needs login
- **WHEN** a user clicks Push and the HTTPS remote rejects the missing login
- **THEN** the sign-in dialog for that host opens, and after saving a token the push is tried again

#### Scenario: SSH remote
- **WHEN** an SSH remote fails to authenticate
- **THEN** the git message is shown and no token dialog opens

### Requirement: Tokens live in the system keychain only
The system SHALL store a git token per host in the system keychain (Keychain on macOS, Credential Manager on Windows) and the optional user name beside it, SHALL pass the secret to the keychain helper through stdin and not on a command line, and SHALL never write the token to a file of the project or the editor or put it into a URL. An empty token SHALL be refused with "Paste a token first."

#### Scenario: Saving a token
- **WHEN** the user pastes a token for github.com and saves
- **THEN** it is kept under the editor's git service for that host and the dialog closes

#### Scenario: No token
- **WHEN** the user saves with an empty token field
- **THEN** the dialog stays and shows "Paste a token first."

### Requirement: Git asks the editor for the password
The system SHALL answer git's askpass prompts when started with the askpass variable set, without a window: a username prompt gets the stored user or `git`, a password prompt gets the stored token, and any other prompt (such as an SSH passphrase) gets no answer and exit code 1.

#### Scenario: Password prompt
- **WHEN** git asks `Password for 'https://ada@github.com':`
- **THEN** the editor prints the token stored for github.com and exits 0

#### Scenario: Passphrase prompt
- **WHEN** git asks for an SSH key passphrase
- **THEN** the editor exits 1 and prints nothing

### Requirement: Build output stays out of git
The system SHALL add the editor's build folder to the repository's own exclude file once (never to a tracked `.gitignore`), so that build output is never staged by "stage all".

#### Scenario: Stage all
- **WHEN** the build folder holds output and the user stages everything
- **THEN** nothing from the build folder is staged
