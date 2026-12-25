# Writing Documentation

| Field | Value |
| --- | --- |
| Status | Living document |
| Date | 2026-12-22 |
| Applies to | Every Markdown document and all API documentation in this repository |

## Abstract

This guide defines how documentation in this repository is written, so that every reader reaches the same understanding of a document. It covers Markdown documents and API documentation written with rustdoc. It sets the structure of each document type, the rules for prose and sources, and which rules a tool checks.

## 1. Introduction

The primary readers of the Markdown documents are coding agents, and the secondary readers are the people who review their work. A person who finds a gap in a document usually asks someone. An agent usually fills the gap with a guess, and the guess becomes code that runs on a device.

Documents must therefore be unambiguous, complete, and consistent in their terms. `docs/avoiding-claudelish.md` adds rules on prose habits. Where the two disagree, this guide prevails.

## 2. Requirements Language

### 2.1. Key Words

Best Current Practice (BCP) 14 defines the key words in this section.

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in BCP 14 [RFC2119] [RFC8174] when, and only when, they appear in all capitals, as shown here.

A document that uses key words contains the paragraph above, verbatim. An author uses a key word only where a requirement matters for correctness, safety, or interoperability, names the party that it binds, and states the consequence of breaking it. Lowercase "must" and "should" are ordinary English.

### 2.2. Terminology

Each term keeps this meaning in every document:

- agent: A coding agent that reads these documents to plan and implement changes.
- author: Any person or agent that writes or edits a document or API documentation.
- reviewer: Any person or agent that checks a change before it is merged.
- owner: The person who owns the repository and the FM-1 used for development.
- owner decision: A statement that the owner made. A document marks it as such, with its date.
- proposal: A statement that the owner has not decided.
- design document: A document under `docs/design/` that specifies a component, a procedure, or a plan.
- research document: A document under `docs/research/` that records what external sources establish.
- enforced rule: A rule that a named tool or lint checks on every change.
- judgement rule: A rule that a reviewer checks, because no tool checks it. A rule in this guide that names no tool is a judgement rule.
- unit: One physical FM-1.
- host: A computer that runs the portable crates or talks to a unit over USB.

## 3. Document Structure

### 3.1. Sections by Document Type

A document has these sections in this order. An author omits an optional section that would be empty.

| Section | Design document | Research document | Guide or standard |
| --- | --- | --- | --- |
| Title, in title case | Required | Required | Required |
| Metadata table: Status, Date, Applies to | Required | Required | Required |
| Abstract, one paragraph with no citations | Required | Required | Required |
| Introduction, or Scope for a research document | Required | Required | Required |
| Requirements Language | If it uses key words | If it uses key words | If it uses key words |
| Terminology | Required | Optional | Optional |
| Body, in numbered sections | Required | Required | Required |
| Conflicts Between Sources | Optional | Required | Optional |
| Open Questions | Required | Required | Optional |
| Security Considerations | Required | Optional | Optional |
| Operational Considerations | Required for a crate | Optional | Optional |
| References | If it cites anything | Required | If it cites anything |

`AGENTS.md` is the instruction file. It has no metadata table or abstract, and its headings are unnumbered and cited by name.

### 3.2. Design Documents

A design document separates owner decisions from proposals. An author MUST NOT present a proposal as decided, because an agent then builds on a choice that the owner never made.

A design document describes a design, never progress. Status, completion dates, and test counts go only into Project Status of `AGENTS.md`, because a copy in a design document goes stale with the next change.

The Security Considerations section states the threat model, what is out of scope, and the residual risk. For a crate it covers unsafe code, untrusted input, build scripts, and dependencies. The Operational Considerations section of a crate lists every Cargo feature with its default, the supported targets, and the failure modes with the recovery for each.

### 3.3. Research Documents

A research document reports what sources say. It follows these rules:

- Each claim cites a source, by a tag such as [WIKI-FLASH] or by a link, and the References section gives the address and the date.
- Each claim, table, or section states its confidence as High, Medium, or Low. Section 3.4 defines the levels.
- A conclusion that no source states is marked "Inferred".
- A figure that a project says it measured is reported as that project's measurement.
- Disagreements go into Conflicts Between Sources, with how the document handles each one.
- What no source answers goes into Open Questions.

An author MUST NOT present a third party's measurement as a measurement by this project, because a later design then rests on a test that nobody here ran. A measurement by this project names the unit revision, the firmware commit, the clock, and the method.

A source that shows no date gets the date on which it was read. An author does not paste long passages of a source.

### 3.4. Confidence Levels

| Level | Meaning |
| --- | --- |
| High | Read in the source code or datasheet concerned, or stated by independent sources that agree |
| Medium | Stated by one credible source, or by several that share an origin |
| Low | Inferred from weak evidence, or stated by sources that disagree |

## 4. Prose

- Paragraphs have one to three sentences that make one point.
- Lists hold steps, definitions, and parallel items. Rationale is prose, because a list drops the words that connect a reason to its rule.
- Tables hold comparisons across options.
- A section states the rule first and the reason after it.
- Each concept has one name in the whole repository, the industry-standard one where it exists. Two names read as two things.
- An abbreviation is expanded on first use, except for universally known ones such as USB and CPU.
- Each requirement is stated in one place and cited elsewhere, because two copies diverge.
- A document uses no humour, idiom, or metaphor.

## 5. Structure for Citation

Sections are numbered, and a document cites another by section number, never by "see above". An author SHOULD NOT renumber an existing section, because every citation to it then points to the wrong place.

File paths, commands, register addresses, and identifiers are written exactly, in code spans, because agents copy them. An address range states whether its end is included. The form `0x4000..0xDC000` excludes its end.

Commands go in fenced code blocks with a language tag. An example of something that does not exist yet says so in its lead-in. Example paths are generic and rooted at `/tmp`, such as `/tmp/projects`.

Diagrams supplement the prose. When they disagree, the prose is authoritative.

## 6. Public Repository

The repository is public. An author MUST NOT put any of these into a committed file, because a push publishes it permanently:

- An email address, a hostname, a network detail, or a local absolute path.
- The serial number, the Bluetooth address, or any other identifier of a unit.
- A flash dump, or a part of one. A dump holds the unit's own data and other people's firmware.
- A vendor binary or a copy of a datasheet.
- A recording, or anything that is made from one, such as samples or a picture of a waveform. The only exception is the seven recordings in `assets/breaks/breaks.bin`, which the owner allowed (OD-115 and OD-137 in Section 3 of `docs/design/architecture.md`).

The host that the unit is connected to is called "the Raspberry Pi 2".

## 7. API Documentation

### 7.1. Audience

The reader knows Rust but may know nothing about synthesis or about the FM-1. An author defines a term from audio or from the hardware, or links to its definition, on its first use in the documentation of each item.

Code and its comments cite no document under `docs/`, no section of one, and no rule identifier. They also hold no project history, such as a milestone. The documents cite the code, never the reverse. `check-doc-references` enforces the citations, and history wording is a judgement rule.

### 7.2. Comments in Code

Rust source in a portable crate contains only API documentation, `# Safety` sections, and safety comments that start with `// SAFETY:`.

By the owner's decision of 2026-12-22, a hardware crate may also contain short comments that explain why. Such a comment gives a reason that the code cannot show, such as a register order that the chip requires or a delay that a datasheet states. It never restates the code.

No file contains a `TODO` or a `FIXME`. In the `justfile`, scripts, and configuration files, the only comments are text addressed to a person, such as the help comment of a recipe.

`check-rust-comments` reports every other comment in Rust source. It accepts ordinary `//` comments only in the crates that `scripts/rust-comment-exceptions.txt` lists. The tool cannot judge whether such a comment is short and explains why, so a reviewer does.

### 7.3. Shape of an Item's Documentation

The documentation starts with a one-sentence summary, then says when to use the item. The standard sections are `# Examples`, `# Errors`, `# Panics`, `# Safety`, and `# Platform support`, in this order, each at most once. `check-doc-headings` enforces the headings.

- A function that the audio path calls states that it is safe to call there, or what makes it unsuitable.
- A parameter with a unit states the unit, such as hertz, frames, or decibels.
- An example compiles as a doctest on the host, uses `?`, and has no `unwrap`. A block that cannot run is marked `no_run`, never `ignore`, which `check-doctest-attributes` enforces.
- Every mentioned item is an intra-doc link.

Crate-level documentation says what the crate does, where it fits among the other crates, whether it is portable, and which Cargo features it has, in a `# Features` section that `check-feature-docs` checks.

## 8. Language

- Spelling is Canadian English, as in colour, behaviour, organize, and licence as a noun.
- Punctuation is ASCII. Prose has no em dashes, en dashes, smart quotes, or semicolons.
- A list of three or more items in a sentence takes the serial comma.
- Headings are in title case.
- Dates use the form 2026-12-22.
- Units have a space and an ASCII symbol, such as 2.9 ms, 40 us, or 464 KiB. KiB is 1,024 bytes and KB is 1,000 bytes.

`check-prose` checks the punctuation and a list of non-Canadian spellings in every Markdown file and in Rust documentation comments. The rest are judgement rules. This command checks one file:

```sh
just check-prose docs/writing-documentation.md
```

## 9. Maintenance

An author updates a document in the same change as the code that it describes. A document that no longer describes the code is a defect, because the next agent implements what it says.

A document has no change log, because git holds its history. The Date field is the date of its last change.

A reviewer checks that:

1. Every document that mentions the changed behaviour is updated.
2. Each new claim has a source, a confidence level, or the mark "Inferred".
3. Owner decisions and proposals are told apart.
4. Section citations still point to the intended section.
5. Nothing listed in Section 6 has entered the repository.

## 10. References

- [RFC2119] Bradner, S., "Key words for use in RFCs to Indicate Requirement Levels", BCP 14, RFC 2119, March 1997, <https://www.rfc-editor.org/info/rfc2119>.
- [RFC8174] Leiba, B., "Ambiguity of Uppercase vs Lowercase in RFC 2119 Key Words", BCP 14, RFC 8174, May 2017, <https://www.rfc-editor.org/info/rfc8174>.
