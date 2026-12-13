# addon-install-marketplace Specification

## Purpose
How add-ons get onto a computer: from the catalog, from a packed archive or from a folder, with checks that what is installed is what the user read, and how updates behave.

## Requirements

### Requirement: The catalog is fetched over https and skips what cannot run
The system SHALL fetch the catalog over https with a time limit and SHALL list only entries whose API version the editor runs and that have a download for this platform, sorted by name. One unreadable entry SHALL not remove the others, and a catalog that is not valid JSON SHALL give "The catalog is broken". File and http protocols SHALL be allowed only in tests or with the catalog override variable.

#### Scenario: Entry for a newer API
- **WHEN** the catalog holds an entry with API 3
- **THEN** it is not listed and the rest are

#### Scenario: No download for this platform
- **WHEN** an entry has downloads only for another platform
- **THEN** it is not listed

### Requirement: Downloads must match their checksum
The system SHALL refuse to install a download whose SHA-256 differs from the catalog's, with "does not match its checksum, so it was not installed", and SHALL limit a download to 200 MB.

#### Scenario: Tampered download
- **WHEN** the bytes downloaded have another checksum than the catalog's
- **THEN** nothing is installed

### Requirement: Archives cannot write outside their folder
The system SHALL list an archive before unpacking and refuse it when any path is absolute or contains `..`, SHALL unpack without restoring owners, and SHALL refuse an archive without the add-on's program.

#### Scenario: Leading out
- **WHEN** an archive holds `../../evil`
- **THEN** it is refused before anything is extracted

#### Scenario: No program
- **WHEN** the unpacked manifest names a program that is not in the package
- **THEN** it is refused with "has no program"

### Requirement: The download must be what the catalog promised
The system SHALL refuse a download whose manifest id or version differs from the catalog entry, or whose permissions are not exactly the entry's.

#### Scenario: Extra permission
- **WHEN** the downloaded manifest asks for `secrets` and the catalog entry does not list it
- **THEN** the install is refused with "asks for other permissions than the catalog says"

### Requirement: Installs are atomic and leave the add-on off
The system SHALL copy an add-on into a staging folder and then replace the old version, so that a failed install leaves no half copy, SHALL leave development folders (.git, target, node_modules) out, SHALL refuse an add-on larger than 200 MiB, SHALL refuse installing a folder onto itself, and SHALL leave a new install turned off.

#### Scenario: Failed copy
- **WHEN** copying fails midway
- **THEN** no staging or half-installed folder is left

#### Scenario: Reinstall
- **WHEN** a newer version is installed over an old one
- **THEN** the old files are replaced and the add-on is off unless the update rule below keeps it on

### Requirement: Updates stay on only when they ask for nothing new
The system SHALL treat only a strictly later numeric version as an update (0.10 follows 0.9, 1.0 equals 1.0.0, non-numeric versions never count), SHALL keep an enabled add-on enabled after an update only when every permission it now asks for was already declared before, and SHALL otherwise leave it off until the user consents again.

#### Scenario: Same permissions
- **WHEN** an enabled add-on updates with the same permissions
- **THEN** it stays on

#### Scenario: More permissions
- **WHEN** an update adds a permission
- **THEN** it is turned off

### Requirement: Catalog icons are safe
The system SHALL store a catalog icon only when its add-on id is a safe file name, the icon is at most 32 KiB and starts with `<svg`.

#### Scenario: Unsafe icon
- **WHEN** an entry's id is `../evil` or its icon is HTML
- **THEN** the icon is not stored
