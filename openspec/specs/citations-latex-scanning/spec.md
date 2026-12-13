# citations-latex-scanning Specification

## Purpose
How the editor reads citations, references, labels, bibliography declarations and includes from LaTeX source, so that every later feature (picker, marks, jump) sees what LaTeX would see.

## Requirements

### Requirement: All cite commands are recognized
The system SHALL read the keys of every LaTeX cite command: the plain, starred, natbib and biblatex families, `\nocite`, and multi-cite commands such as `\cites` and `\autocites`, including optional arguments, comma lists that span lines, and `\nocite{*}` meaning every entry is cited.

#### Scenario: Optional arguments and lists
- **WHEN** a document contains `\citep[see][p.~3]{c, d}` and `\citealp{w,` followed by a line break and `x}`
- **THEN** the keys c, d, w and x are all found, each with the range of its own name

#### Scenario: Multi-cite
- **WHEN** a document contains `\cites(Pre)(Post)[1]{q}[2]{r,s}`
- **THEN** the keys q, r and s are found

#### Scenario: Commands that only look like cites
- **WHEN** a document contains `\citestyle{plain}`, `\citetext{not a key}` or `\DeclareCiteCommand`
- **THEN** no key is read from them

#### Scenario: Cite all
- **WHEN** a document contains `\nocite{*}`
- **THEN** the document is marked as citing every entry and `*` is not read as a key

### Requirement: Hidden text holds no commands
The system SHALL ignore citation, reference and label commands inside `%` comments (but not after `\%`), `verbatim` and listing environments, `\verb`, and `\iffalse` blocks, including nested conditionals inside them.

#### Scenario: Commented and verbatim text
- **WHEN** a document has `% \cite{commented}`, a `\begin{verbatim}` block with a `\cite`, and `\iffalse \cite{off} \fi`
- **THEN** none of those keys is read, while `\cite{visible}` after them is

#### Scenario: Escaped percent
- **WHEN** a line reads `\% \cite{after-escaped-percent}`
- **THEN** the key is read, because the percent does not start a comment

### Requirement: A key being typed does not swallow the file
The system SHALL stop reading a cite argument that was never closed at the end of its paragraph, so that text typed in the middle of editing does not hide later citations and labels.

#### Scenario: Unclosed brace
- **WHEN** the text is `\cite{smi`, an empty line, and then `\label{x} \cite{b}`
- **THEN** the label x and the key b are still found

### Requirement: References and labels
The system SHALL read the names in all reference commands (`\ref`, `\eqref`, `\autoref`, `\pageref`, `\nameref`, `\hyperref[..]`, `\vref`, and the cleveref commands including `\crefrange` and `\zcref`), splitting comma lists for the cleveref family, and SHALL read each `\label` with its line, the environment or sectioning command it belongs to, and the caption of its float or the title of its section.

#### Scenario: Cleveref lists
- **WHEN** a document contains `\cref{c,d}` and `\Cref{ e }`
- **THEN** the references c, d and e are found, with the spaces removed

#### Scenario: Plain ref is not split
- **WHEN** a document contains `\ref{o,p}`
- **THEN** the single reference name `o,p` is read

#### Scenario: Label context
- **WHEN** a label follows `\caption` in a `figure`, and another stands in an `equation`
- **THEN** the first has env figure and the caption text without braces, the second has env equation and no caption

#### Scenario: Macro definitions
- **WHEN** a label appears in the body of `\newcommand` with `#1`
- **THEN** it is not read as a label

### Requirement: Label before caption is noticed
The system SHALL record that a `\label` stands before the `\caption` of its float, because `\ref` then gives the number of the section instead of the float.

#### Scenario: Early label
- **WHEN** a figure has `\label{fig:early}` and later `\caption{...}`
- **THEN** that label is marked as before its caption, and a label after the caption is not

### Requirement: Bibliography declarations and packages
The system SHALL read `\bibliography`, `\addbibresource`, `\addglobalbib`, `\addsectionbib` and `refsection` arguments with the range of each name, treat `[location=remote]` resources as remote and non-BibTeX `datatype` resources as foreign, and SHALL read the package names with their options, so that backend choice such as `backend=biber` is known.

#### Scenario: Declaration kinds
- **WHEN** a document has `\addbibresource{refs/main.bib}`, a remote resource, a `datatype=ris` resource and `\bibliography{refs/a, refs/b}`
- **THEN** four local-or-flagged declarations are found in order, `refs/a` and `refs/b` are separate names, and the remote and ris ones are flagged so they are not reported as missing

### Requirement: Includes and project roots
The system SHALL read `\input`, `\include`, `\subfile`, `\import` and `\subimport` targets, `\externaldocument` names with their prefix, `thebibliography` `\bibitem` keys as citable keys, and the main file named by a `% !TEX root =` comment or by `\documentclass[main.tex]{subfiles}`.

#### Scenario: Input forms
- **WHEN** a document has `\input{chapters/intro}` and `\input chapters/plain`
- **THEN** both targets are found

#### Scenario: Root comment
- **WHEN** a file begins with `% !TEX root = ../main.tex`
- **THEN** it names `../main.tex` as its main file

#### Scenario: Hand-made bibliography
- **WHEN** a `thebibliography` environment defines `\bibitem[Knuth]{knuth84}`
- **THEN** knuth84 counts as an existing key
