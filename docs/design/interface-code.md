# Interface Code and Its Image for the Emulator

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-24 |
| Applies to | The crates `vave-ui`, `vave-demo`, and `vave-web`, the image `vave-prototype`, and the two pages |

## Abstract

The crate `vave-ui` turns presses and turns of the controls into changes of a song, and the song into pictures and lights. The image `vave-prototype` runs this crate with simple sounds, so that the owner can try the interface in the web version of the emulator. A page of this project runs the same source without the emulator, also on a phone. This document specifies the parts of the crate, how it draws, what keeps the image away from the unit, and the two pages.

## 1. Introduction

The screens and what each control does are planned on the branch `feature/interface-design`. This document covers only the code. Everything here is a proposal, except these points, which the owner decided on 2026-12-24:

- The interface can be tried in the emulator.
- The palette.
- Larger shapes are rounded, and the notes in the step editors are rectangles.
- The icons of the drums.
- The page of the simulation is published.

The font Rubik was shown to the owner, who did not object. That is not a decision.

## 2. Terminology

- session: The song, the sequencer, and the mixer, which the interface changes.
- strip: Eight rows of the display, the part that is drawn at once.
- coverage: How much of a pixel a shape covers.
- page: The files that a browser loads. Section 5 tells the two pages apart.

## 3. The Crate `vave-ui`

| Part | Content |
| --- | --- |
| `Interface` | The present screen, the held controls, and the notes that wait for a second tap. It takes an `Event` with its time and changes the session. |
| `Session` | The song and the sequencer of `vave-seq`, a mixer, and the peaks of the tracks |
| `Picture` | Goes through the 30 strips and passes on only the regions that changed |
| `canvas` | The only functions that write pixels: rectangle, rounded rectangle, frame, part of a frame, rectangle with a place in sixteenths of a pixel, icon, and text |
| `Lights` | Which controls are lit |

A key that holds a note changes this note only while the editor that it was pressed in stays open. When an editor opens or moves to another page, the keys that are down only sound until they go up. A short press removes a note only if nothing else happened meanwhile. A turn of a knob, a press of any button, or another screen at the release each keep the note, whichever control goes up first. A black key keeps a held step of drums or a break, too, because it has no function in that editor. In a melody each key is a note of its own, so a short press of two keys removes both notes.

The interface has no clock. Each call gets the time in milliseconds, so a test can state exactly when a key was pressed. A second tap counts within 250 ms, which one constant sets.

The memory holds one strip and a checksum for each tile of 30 by 8 pixels, and no whole picture. A shape is drawn once for each strip that it touches, so every function computes a pixel from its place on the display and never from the strip. A test compares pictures drawn with different strips. It also compares the checksums of nine pictures with stored ones, so a change of what a screen shows needs new checksums, and somebody looks at the new picture first.

All colours are in the module `theme`, with names for their purpose. No other module names a colour value or writes a pixel. Icons and characters are tables with 4 bits of coverage for each pixel. The characters are pictures of Rubik 2.300 in two sizes, under the SIL Open Font License 1.1 [RUBIK].

`just interface-shapes` draws these tables from the font in `assets/rubik/`, which the page uses, too. `just check` compares them with the committed ones. The script pins Pillow 11.3.0, because Pillow 12.0.0 and 13.0.0 contain FreeType 2.14, which gives many characters another width (measured).

The palette takes its dark tones, its track colours, and the ends of its pan scale from Tokyo Night (Apache-2.0) [TOKYO], and its yellow, white, and grey tones from the palette of Radix (MIT) [RADIX].

## 4. The Image `vave-prototype`

One core renders the sound and draws. The main loop hands over a finished block of 256 frames, renders the next one, and uses the time that is left for one strip after another. An interrupt scans the panel every 200 us, half as often as the board support crate recommends, because the emulator has to emulate each scan. When a block comes late, the image writes a line to the log and takes one voice from the pads.

The crate `vave-demo` makes the sounds. The bass and the pads use the synthesizer of `vave-engine`. Drums and breaks are placeholders of a sine and noise, so there are no samples.

The image is for the emulator only. It has no recovery core, starts no watchdog, and does not switch the clock. These things keep it away from the unit:

- Its first screen says that it must never be flashed.
- `device-package`, `flash-check`, and `flash` accept only `vave-firmware` and `vave-firmware-test`.
- The check of a package rejects an application that holds the address of the log register, whatever name the file and the package have (Section 4.3 of `docs/design/flash-gate.md`). This image writes its log there.
- Its package names the product `EMULATOR`. M-Flasher installs only a package that names the connected model (Section 4.1 of `docs/design/flash-gate.md`).
- The CRCs of the package's list and of its `flash.bin` are wrong, and its application is scrambled with another key than that of the chip. The emulator checks neither CRC and reads the key from the package.

Nobody has tried to install the package, so the last two points are not shown to stop an installer. They also do not stop anyone who installs the plain image with another tool.

## 5. The Pages

### 5.1. The Page of the Emulator

`just emulator-page` builds the page of fm1-emu with this image and serves it on 127.0.0.1. The commit identifies all files of the emulator, and Cargo checks its crates against their published checksums. The server sends the header `connect-src 'self'`, so the browser neither loads other firmware nor sends the image anywhere. The list of the page holds only this image, and the parts of the emulator's site for its authors and for another device are left out.

A control is held by a click with Shift and released by another click or by Esc. On the computer's keyboard, a key is held as long as it is pressed. The keys F3 to B3 and the four knobs have no key on the keyboard, so they need the mouse.

### 5.2. The Page of the Simulation

`just interface-page` builds a page of this project and serves it on 127.0.0.1. The page runs no emulator and holds no firmware. The crate `vave-web` compiles `vave-ui`, `vave-seq`, and the sounds of `vave-demo` to WebAssembly, so the page plays and draws with the same source as the image. It leaves out the drivers, the timing of the chip, and its limits.

The emulator was the first plan for this page. It can start the plain image without a package, but it is too slow for a phone. The table shows the measured processor time as a share of one core of a desktop computer (Core i7-12650H, Node, load average 46 to 61 on 16 threads).

| Case | Emulator at 200 MHz | Simulation |
| --- | --- | --- |
| Stopped | 120 % | 2.5 % |
| The clips of a scene play | 122 % | 3.9 % |

| File | Purpose |
| --- | --- |
| `vave_web.wasm` | The interface and the sounds |
| `worklet.js` | Runs the module in the audio thread, which paces it, and sends pictures and lights to the page |
| `main.js` | The controls, the display, and the comparison of the rendered sound with the clock |
| `load.js` | Says so when `main.js` does not load or cannot run |
| `index.html`, `style.css` | The page |
| `rubik.ttf` | The font of the page |
| `licences.txt`, `gpl-3.0.txt` | The licences of the parts and of the page |

- After each block of 128 frames, the module draws 3 strips, so no block waits for a whole picture.
- A control is down as long as a finger, a key of the computer, or the latch holds it. Hold latches the next control that is tapped, and a click with Shift does the same. A tap releases it.
- The button Start is disabled and says that the page loads until `main.js` can handle it, and again while the module loads after a press. If `main.js` does not load, the page says so.
- When the sound runs at less than 97 % of its speed for two seconds, the page says so with the measured share.
- When the system stops the sound while the page shows, the page releases all controls and says so. The next touch or key resumes the sound.
- The page prevents zooming with two fingers on the controls. After a zoom in the text, two fingers anywhere zoom out again.
- On a telephone on its side, the display takes the full height, and the controls stand beside it.
- A policy in `index.html` lets the browser load scripts, fonts, and data only from the page's own address. The page stores nothing.
- `scripts/interface-page` fails if the page holds another file than those of the table, or if a file names a directory, the host, or the user of the computer that built it.
- The page links the commit from which it was built. `just interface-page-publishable` builds it only from a clean commit on `origin/main`.
- The build uses one pinned release of Rust, so its output and the licences of the parts stay the same.

### 5.3. Publishing

The workflow `.github/workflows/pages.yml` publishes the page on GitHub Pages, where everyone can see it. It starts only by hand and only on `main`. Its first job builds the page with `just interface-page-publishable` and uploads the files. Its second job may publish, so it checks out nothing and runs no code of the repository. `just check-workflow-pins` accepts the permissions `pages: write` and `id-token: write` in this job and nowhere else. In return, it requires that the workflow starts only by hand, that this job names the environment `github-pages`, and that every step of it uses `actions/deploy-pages`.

The repository on GitHub needs these two settings, which only a person with access to its settings changes:

- Pages is on, and its source is GitHub Actions.
- The environment `github-pages` exists, and its deployment branches are limited to the branch `main`.

`just interface-page-publish` reads both settings and starts nothing if one of them is different or cannot be read. When the run appears, the recipe compares its commit with the `main` that it checked, and cancels the run if they differ. `just publish-page-self-test` checks this with a stand-in for `gh`.

These conditions hold for every page that is published:

- It holds no recordings, and nothing that is made from them, such as pictures of waveforms.
- It holds no code of the manufacturer and no package that a person could install on a device.
- `licences.txt` names every part that is the work of others, with its licence.
- It names no person, computer, or directory.
- It sends no request to another server.
- It has passed a review of these points since its last change.

## 6. Open Questions

1. How much of one core the interface needs on the unit is not known. The emulator counts one cycle for each instruction, and the chip needs more.
2. The projects, the question about unsaved changes, and the editors of the sampler and the drum kit are planned and not built.
3. The speed of the simulation on a real phone is not measured.

## 7. Changes for the Real Firmware

These points came up in the review of the first version. They are recorded here and not built.

- The interface now changes the session directly. In the firmware, the audio path owns the sequencer, so the interface has to send commands one way and read a snapshot the other way.
- The values of the mixer are in this crate. They belong to the engine or to the project.
- Each track has a fixed instrument. A project will choose it.
- The editors expect steps of a sixteenth and notes with a number. `vave-seq` also has other step lengths and degrees of a scale.

## 8. Security Considerations

The threat is a flash write of this image by mistake, because a unit without the recovery functions may not come back. Section 4 lists what prevents it. An agent that acts against the rules of `docs/design/device-access.md` is out of scope. `vave-ui` holds no unsafe code and has no build script. Its events come from the panel and not from outside the device.

Samples stay out of the repository, and this image has none. An image with samples may not be uploaded either.

## 9. Operational Considerations

- `vave-ui` has no Cargo features. It uses `core`, `vave-mod`, and `vave-seq`, and runs on the host and on the target.
- `vave-firmware` has the feature `emulator-prototype`, which is off by default and builds the binary `vave-prototype`.
- `vave-demo` and `vave-web` have no Cargo features. `vave-web` uses the standard library and runs in a browser and on the host.
- A full song refuses a new note. The interface keeps the song as it is, and a flag tells the caller.
- If the browser cannot emulate the image in real time, the sound breaks up. Another clock can be chosen in the page. At 120 MHz the image itself is too slow, and at 160 MHz it is not (measured in the emulator).

## 10. References

- [RADIX] The palette of Radix, the repository `radix-ui/colors` on GitHub, read on 2026-12-24.
- [RUBIK] Rubik, version 2.300, read on 2026-12-24, <https://github.com/googlefonts/rubik>.
- [TOKYO] Tokyo Night, read on 2026-12-24, <https://github.com/folke/tokyonight.nvim>.
