# User Interface

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-25 |
| Applies to | The screens of the firmware, and what the keys, buttons, and knobs do on them |

## Abstract

The interface is a hierarchy of screens. EDIT opens whatever is selected or held, HOME goes back up one level, and holding HOME leads to the overview. The owner has decided on these rules, on screens without help text or names under icons, on the colour palette and rounded shapes, on black keys that switch the screen, and on the main content of five screens: the overview that launches and stops clips, the step editors of a drum clip and of a melody, the grid of the sampler, and the editor of one chop. The owner has also decided how the user reaches the modulators and assigns them to parameters, and what the first page of a hi-hat shows. How the user chooses a synthesizer engine is decided provisionally. Most other controls are proposals or open questions, and one table lists what each control does on each screen.

## 1. Introduction

The planning of the screens and controls (OD-48) records its results here. OD and PROP numbers refer to Sections 3 and 5 of `docs/design/architecture.md`.

Section 3 describes what the owner decided. Section 4 holds wishes and ideas of the owner, which are not decisions. Section 5 holds proposals of the project, which the owner has not confirmed. A clickable prototype for trying out the flow between the screens runs in the web emulator fm1-emu, as the owner suggested (Section 4 of `docs/design/interface-code.md`). Its image is only for the emulator, and nobody flashes it.

The owner tried the published page of the interface on a phone, but judges the interface on the unit (OD-133). Section 3 of `docs/design/roadmap.md` proposes when the firmware for that is built. The sampler of the page has to show filled chops (OD-134), and the page may hold the real recordings of the breaks (OD-137). The conditions in Section 5.3 of `docs/design/interface-code.md` allow no recordings and nothing made from them, so they have to change before such a page is published.

Section 6 of `docs/research/hardware.md` lists the keys, buttons, knobs, and screen of the FM-1. Three of its facts shape this design: the unit has no back button, the knobs cannot be pressed, and sending a full frame to the screen takes about 77 ms.

## 2. Terminology

Section 2 of `docs/design/architecture.md` defines the musical terms.

- sampler: The instrument that plays breaks (OD-10, OD-90).
- chop: One of the 16 parts of recordings that a sampler track holds ready to play. Each has its own recording, start, and end.
- level: The position of a screen in the hierarchy. An editor is one level below the screen that opened it.
- overview: The main screen of one project, one level above its tracks. The owner calls it the overview page or the home screen.
- step editor: The screen that shows the steps of one clip.
- first screen of a track: The screen that opens when the user opens the track. For a sampler, it is the grid.
- hit: One of the 8 drums of a drum kit.
- picker: The screen on which the user chooses a synthesizer engine.
- screen for performing: A screen that is used while the music plays, such as the overview or the mixer.
- screen key: One of the first six black keys from the left, which switch between the screens for performing.
- melody: The notes of a clip on a synthesizer track.
- EDIT alone: EDIT pressed while nothing else is held.
- knob: One of the 7 encoders. SELECT is a knob, and SEL is a button.

## 3. Owner Decisions

### 3.1. Levels

EDIT goes down one level, and HOME goes up:

- EDIT alone opens whatever is selected or highlighted (OD-109).
- Holding a thing and pressing EDIT opens the editor of exactly that thing, on the whole device (OD-66).
- A tap on HOME goes up one level. In the overview, it opens the list of projects (OD-110).
- Holding HOME leads straight to the overview (OD-110).

EDIT acts when it is released, because holding it also gives the undo (OD-116 and Section 3.15).

The owner said about OD-109: "I need to think more about the details". The details can therefore change.

| Screen | Action | Result |
| --- | --- | --- |
| Overview | EDIT alone, with a sampler track selected | Grid of the sampler |
| Grid of the sampler | Hold a key and press EDIT, or EDIT alone with a chop highlighted | Editor of that chop |
| Editor of a chop | Tap HOME | Grid of the sampler |
| Grid of the sampler | Tap HOME | Overview |
| Overview | Tap HOME | List of projects |
| Any screen below the overview | Hold HOME | Overview |

### 3.2. Text on the Screen

No screen shows help text. The help is in the documentation on the web (OD-67). Icons have no names under them, even if they are hard to guess (OD-114).

### 3.3. Grid of the Sampler

The screen shows a grid of 4 x 4 cells and nothing else. Each cell holds the number of a chop, from 1 to 16, and its waveform (OD-68). Pressing a key highlights the chop on that key and plays it.

### 3.4. Editor of a Chop

This screen shows only the waveform, the start, and the end of one chop (OD-69).

The table in Section 5.4 lists the functions of its knobs. How the user switches between the start and the end is a proposal.

When the view is zoomed in closely, the values of the start and the end have decimals. Question 8 in Section 6 asks for the details.

### 3.5. Unsaved Changes

When the user opens another project, the unit first saves the changes of the open one. If a setting of the unit is on, it asks instead (OD-59). Section 4.1 describes the question.

A tap on HOME in the overview only shows the list of projects (OD-110). Looking at the list saves nothing, and the music goes on.

### 3.6. Overview

The overview shows the four tracks as large squares, each with four smaller squares for its clips. It is also the clip launcher. While a clip plays, a line runs clockwise along the border of its square and shows the progress through the clip (OD-71).

The light of each clip's white key shows the state of the clip:

- The light of a playing clip flashes (OD-130).
- The light of a clip that has content and does not play is lit without flashing (OD-132).

Pressing the key of a playing clip again stops the clip at the start of the next bar (OD-131). Section 5.4 proposes the details of the lights and the stop.

### 3.7. Colours

The four main colours stand for the four tracks on every screen, and for nothing else. The sampler tells the breaks apart by shades of the colour of its track (OD-72).

The step editor of a melody is an exception. Its notes do not have the colour of their track. Their hue shows the pan, with one scale for all tracks (OD-81), and their brightness shows the level (OD-79).

The palette combines two published ones (OD-83). Tokyo Night [TOKYO] gives the dark surfaces, the four tracks, and the pan. The palette of Radix, `radix-ui/colors` [RADIX], gives the yellow of the selection and the white tones. Section 5.5 proposes the values for each use. The look is not final (Section 4.5).

### 3.8. Start Without a Saved Project

If no project is saved, the list of projects does not appear after switch-on, and the unit starts with an empty project. Its tracks 1 to 4 have the drum kit, the sampler, the synthesizer, and the synthesizer again (OD-119). A demo project that the owner will make replaces the empty one later (OD-60).

### 3.9. Step Editor

The step editor of a drum clip shows all 8 hits of the kit, each as a row. SELECT chooses a hit, and the 16 white keys insert it at the steps in view (OD-74).

In the step editor of a melody, all 27 keys are piano keys. Pressing keys enters notes at the selected step. A key that is held while the step advances makes its note last through these steps. The owner suggested a knob for advancing the step (OD-76).

Values such as the level and the pan belong to each note and not to the step. To change them, the user holds the note, which can be new or already at the selected step, and turns a knob (OD-78).

Section 3.7 describes the colours of the notes in a melody. If a note began at an earlier step and still lasts at the selected one, its key means that note (OD-80).

In the step editor of any clip, OCT+ moves the view 16 steps to the right, and OCT- moves it 16 steps to the left (OD-75). This also holds for a melody, because these buttons turn the pages on every screen that has pages (OD-112).

### 3.10. Screen Keys

The first six black keys switch between the screens for performing. A tap on a key switches to its screen. Holding the key shows the screen only until the key is released (OD-77).

Two of the screens are the overview and the mixer, and the others are open. The step editor of a melody is an exception, because its black keys play notes (OD-76).

### 3.11. Shapes

Larger shapes have rounded corners, such as the squares of the overview. The notes in the step editor of a melody stay rectangles (OD-82).

### 3.12. Modulators

On the overview, the LFO button replaces the 16 squares of the clips with the 16 modulators, four for each track. This view shows information about each modulator without clutter.

| Action on the overview | Result |
| --- | --- |
| Hold LFO | The view shows as long as the button is held. Releasing it after a hold does nothing more (OD-104). |
| Hold LFO and press a white key | The modulator of that key opens. Each track has four of the 16 keys (OD-105). |
| Tap LFO | The view stays, with a yellow outline on one modulator. SELECT moves the outline through all 16, and SEL or EDIT opens the modulator (OD-106). |

On the screen of a modulator, EDIT opens a page with all its connections (OD-111).

On its own screen, a modulator can be switched between two ways of moving a parameter (OD-107):

- Unipolar: It moves the parameter from the set value by the chosen amount in one direction, which is positive or negative.
- Bipolar: The set value is the midpoint, and the parameter moves in both directions.

A modulator is assigned on the screen that shows the parameter. The user holds LFO and turns the knob of the parameter, which is one of knobs 1 to 4. While LFO is held, ALGORITHM chooses which of the four modulators of the track is assigned (OD-108).

### 3.13. Pages

If a screen has several pages, OCT+ moves forward to the next one, and OCT- moves back (OD-112). In a step editor, a page is 16 steps (OD-75).

### 3.14. Sends

The two effects that all tracks share are called sends. Each send gets one free effect, with delay and reverb at the start (OD-113). Section 6 of `docs/design/roadmap.md` holds the work that this needs.

### 3.15. Undo

Holding EDIT and pressing OCT- undoes one step. Holding EDIT and pressing OCT+ redoes it. If one of these buttons was pressed while EDIT was held, releasing EDIT opens nothing (OD-116).

### 3.16. First Page of a Hi-Hat

The page shows two pictures side by side, each above the two knobs that change it (OD-139):

| Picture | Knobs | What the knobs do |
| --- | --- | --- |
| Left: the wave that dies away | 1 and 2 | `Bite` and `Decay` |
| Right: a filter curve | 3 and 4 | `Tone` moves the peak, and `Low cut` moves the edge. What the low cut removes turns grey. |

### 3.17. Choice of a Synthesizer Engine

This way is provisional, because the owner wants to come back to it (OD-140):

1. Turning ALGORITHM on the first screen of a synthesizer track opens the picker. It shows four pictures, one for each engine of OD-57.
2. SEL confirms the choice, and HOME cancels it.

The settings that the engines share stay, such as the envelope of the loudness and the glide. The settings of the new engine start with a good basic sound. A preset brings its engine with it.

Undo should bring the old engine back. Section 5.11.2 lists what the present design lacks for this choice.

## 4. Wishes and Ideas of the Owner

The owner named the content of Sections 4.1 and 4.2 on 2026-12-24, called it "some ideas", and asked for suggestions.

### 4.1. Question Before Another Project Opens

With the setting of Section 3.5 on, the unit offers three choices. The SELECT knob moves between them, and the SEL button confirms. The screen shows icons and no words.

| Choice | On the screen | Direct button |
| --- | --- | --- |
| Save, then open the other project | A green button with a floppy disk | SAVE, which flashes |
| Open the other project without saving | A red button with a floppy disk under a circle with a diagonal line | None. The user turns SELECT and presses SEL, which is lit. |
| Cancel, which stays in the project and saves nothing | The owner named no icon | HOME, which flashes |

### 4.2. Use of the Controls

"Ideally, we make full use of the various buttons on MVAVE and as well as the knobs." Section 5.4 proposes how.

### 4.3. Earlier Ideas

The owner said about these ideas on 2026-12-24: "At this point, I'm just brainstorming. This isn't hard ideas."

- Projects, clips, and arranging need levels too: "we have to think about the hierarchical flow of the UI".
- The keys should make sound on the first screen: "ideally, when the device first switches on, a new user could immediately start playing sounds". The first screen should be "one that allows a new user to immediately start pressing keys and have the device make sounds".
- Without a saved project, the unit might "go directly into some other screen" than the list of projects. The owner did not name that screen.
- A tutorial in the browser could run beside the unit. Section 6 of `docs/design/roadmap.md` describes it.

### 4.4. Performing

The owner named these wishes on 2026-12-24 and called the functions of the mixer "to be determined". Section 5.7 proposes them.

- The mixer is there "so that we could mix, and change levels of tracks".
- On the mixer, the white keys mute and solo tracks: "from the mixer screen, I would think we want to use the white keys to mute and solo tracks."
- The square of a clip on the overview could show the notes of the clip.

### 4.5. Refining the Look

The owner said on 2026-12-24 that the aesthetics need "a lot of refinement". The palette and the shapes of Sections 3.7 and 3.11 are therefore a direction, and their details can change.

### 4.6. Splitting a Note

For the step editor of a melody, the owner said on 2026-12-24 that "maybe" there should be a quick double tap: "a double tap can split the note at the current step, so that it's the one ends and one begins at the step". The prototype gets this function, so that the owner can try it. Section 5.8 proposes the details.

### 4.7. Use of Spare Computing Power

If computing power is left, the owner wants to consider a fourth effect slot for each track, or animations and other decoration of the screens. Section 6 of `docs/design/roadmap.md` holds both wishes.

## 5. Proposals

### 5.1. Hierarchy

| Level | Screen | Reached from |
| --- | --- | --- |
| 1 | List of projects | The overview, with a tap on HOME (OD-110) |
| 2 | Overview of one project | The list of projects, any level below, with HOME held (OD-110), or, once the demo project exists, switch-on without a saved project (Section 5.2) |
| 2 | The other screens for performing, such as the mixer | Their screen keys (OD-77) |
| 3 | A track | The overview, with EDIT alone, which opens the selected track, or switch-on with the empty project (Section 5.2) |
| 3 | The step editor of a clip | The overview, with the key of the clip held and EDIT |
| 3 | The view of the 16 modulators | The overview or a track, with a tap on LFO (OD-106 and Section 5.10.2). While LFO is held on the overview, the view is only a preview (OD-104). |
| 4 | A part of a track, such as a chop or a step | Its track |
| 4 | The pages of a synthesizer | The first screen of the track, where EDIT opens the selected card (OD-109 and Section 5.11.1) |
| 4 | The picker | The first screen of a synthesizer track, with a turn of ALGORITHM (OD-140) |
| 4 | The pages of a hit | The first screen of a drum track, with EDIT alone for the selected hit (OD-109), or with the key of a hit held and EDIT (OD-66) |
| 4 | The effects of a track | FX |
| 4 | The page of one modulator | The view of the 16 modulators, with SEL or EDIT (OD-106), or the overview, with LFO held and a white key (OD-105) |
| 5 | The page of one insert | The effects of the track, where SELECT chooses a card and EDIT opens it (OD-109 and Section 5.10) |
| 5 | The connections of one modulator | Its page, with EDIT (OD-111) |

A tap on HOME leads from each screen to the one above it (OD-110). What it does on the screens for performing is open (question 12 in Section 6).

### 5.2. Start of the Unit

With saved projects, the list of projects appears after switch-on (OD-60). The last project is already selected, and one press opens it.

Without a saved project, the unit opens the empty project (Section 3.8) inside its first track. Every track of that project has an instrument, so the keys play at once, as the owner wished (Section 4.3). HOME leads to the overview, where the keys are silent as long as the clips are empty.

Once the demo project replaces the empty one, the unit starts on the overview instead, where every clip key starts music.

### 5.3. Saving and Loading

Saving and loading need playback to be stopped. Opening another project therefore stops playback first, before the unit saves or loads. Switching without a stop comes later (OD-118).

### 5.4. Controls

This table gives the functions that change with the screen. A cell or a part of one that cites an owner decision (OD) is decided, provisionally in the case of OD-140, and the rest is proposed. A hyphen means that nothing is proposed yet.

| Screen | White keys | Black keys | SELECT | Knobs 1 to 4 | PRESETS and ALGORITHM |
| --- | --- | --- | --- | --- | --- |
| Overview | Launch the 16 clips or stop a playing one (OD-131), four keys for each track. The lights show the state of each clip (OD-130, OD-132). | Section 5.6 | Selects the track (OD-73) | Set the mixer levels of tracks 1 to 4 | General function |
| Mixer | Four keys for each track (Section 5.7) | Section 5.6 | Chooses the row | Change the value of the row for tracks 1 to 4 | General function |
| First screen of a synthesizer track | Play the instrument | Play notes (Section 5.6) | Chooses the card, and EDIT opens it (OD-109) | Change the main values of the four cards (Section 5.11.1) | ALGORITHM opens the picker (OD-140). PRESETS has its general function. |
| Pages of a synthesizer | Play the instrument | Play notes (Section 5.6) | - | Change the values of the page (Section 5.11.1) | General function of PRESETS. ALGORITHM: - |
| Picker | - | - | - | - | ALGORITHM moves through the four engines. SEL confirms, and HOME cancels (OD-140). |
| First screen of a drum track | Play the 8 hits, each on two keys (Section 5.11.3) | Section 5.6 | Chooses the hit, and EDIT opens it (OD-109) | Change the pitch of the kit and three values of the selected hit (Section 5.11.3) | General function of PRESETS. ALGORITHM: - |
| Pages of a hit | Play the 8 hits, as on the first screen | Section 5.6 | - | Change the values of the page (Section 5.11.4). Those of the first page of a hi-hat are decided (OD-139). | General function of PRESETS. ALGORITHM: - |
| Grid of the sampler | Highlight and play the 16 chops (OD-68) | Question 4 in Section 6 | - | - | General function |
| Editor of a chop | - | - | Chooses the start or the end | 1 moves it in coarse steps, and 2 in fine steps. 3 zooms the waveform. 4 scrolls it, and changes neither the zoom nor the start or the end (OD-69). | PRESETS changes the break (OD-69) |
| Step editor of a drum clip | The 16 steps in view (OD-74) | Question 4 in Section 6 | Chooses the hit (OD-74) | Change the values of the held note (OD-78 and Section 5.8) | General function |
| Step editor of a sampler clip | The 16 steps in view | Question 4 in Section 6 | Chooses the chop | Change the values of the held note (OD-78 and Section 5.8) | General function |
| Step editor of a melody | Enter notes at the selected step (OD-76) | Enter notes, as the white keys do (OD-76) | Moves the selected step. OD-76 suggests a knob, and SELECT is the proposed one. | Change the values of the held note (OD-78 and Section 5.8) | ALGORITHM scrolls the view up and down |
| Effects of a track | Play the instrument | Section 5.6 | Chooses the card, and EDIT opens it (OD-109) | - | General function |
| Page of an insert | Play the instrument | Section 5.6 | - | Change the values of the insert (Section 5.10.1) | General function |
| View of the 16 modulators | Open the modulator of the key. This is decided while LFO is held (OD-105), and proposed while the view stays. | - | Moves through the 16 modulators (OD-106) | - | General function |
| Page of a modulator | Play the instrument, or select one of the 16 steps on the page of the steps | Section 5.6 | - | Change the values of the modulator (Section 5.10.2) | General function |
| Connections of a modulator | Play the instrument | Section 5.6 | Chooses the connection | 1 changes the amount | - |

The general function of PRESETS is to change the content: a preset, a break, or a sample. That of ALGORITHM is to change the kind: the engine of a synthesizer, or the type of an effect. While LFO is held on a screen with parameters, ALGORITHM chooses the modulator instead (OD-108).

The buttons do the same on every screen, except LFO, SEL, OCT-, and OCT+. Tapping a button opens its page or does its action, as the next table shows. Holding a button gives a second function.

| Button | Function |
| --- | --- |
| HOME | A tap goes up one level, and in the overview it opens the list of projects. Holding it leads to the overview (OD-110). In the picker, it cancels (OD-140). Held with OCT- or OCT+, it changes the octave on screens with pages (proposal, described below). |
| EDIT | When released, opens whatever is selected (OD-109) or held (OD-66). Held with OCT- or OCT+, it undoes or redoes one step (OD-116). |
| SEQ | Steps of the clip |
| ENV | Envelopes of the instrument |
| LFO | Tapping it opens the view of the 16 modulators, from the overview (OD-106) or from inside a track (Section 5.10.2). Holding it shows this view on the overview (OD-104), and assigns a modulator on a screen with parameters (OD-108). |
| FX | Inserts and sends of the track (Section 5.10.1) |
| ARP | Note effects of the track |
| GLO | Tempo, swing, and settings. The mixer has its screen key instead. |
| SAVE | Saves the project |
| SEL | Confirms, also in the picker (OD-140). In the view of the 16 modulators, it opens the selected one (OD-106). |
| OCT-, OCT+ | Turn the pages on every screen that has pages (OD-112), which are 16 steps each in a step editor (OD-75). On the other screens, they change the octave. While EDIT is held, they undo and redo (OD-116). |
| PLAY/STOP, REC | No proposal beyond their names yet |

Where OCT- and OCT+ turn the pages, holding HOME and pressing one of them changes the octave of the keys (proposal, question 1 in Section 6). Holding HOME also leads to the overview (OD-110). The unit therefore waits for a short time before it goes there. If OCT- or OCT+ is pressed within this time, HOME neither leads to the overview nor counts as a tap.

On the overview, the light and the key of a clip depend on its state. The parts without an OD number are proposals:

| State of the clip | Light of its key | A press of its key |
| --- | --- | --- |
| Empty slot | Dark | Question 27 in Section 6 |
| Has content and does not play | Lit without flashing (OD-132) | Launches the clip |
| Waits for its launch | Flashes twice as fast as that of a playing clip | Takes the launch back |
| Plays | Flashes (OD-130) with the beat | Stops the clip at the start of the next bar (OD-131) |
| Plays and waits for its stop | Flashes twice as fast as that of a playing clip | Takes the stop back, so the clip plays on |

OD-132, read literally, keeps the light of a clip that waits for its launch lit without flashing until the clip starts. The owner therefore has to confirm the fast flash (question 26 in Section 6).

These lights cannot show the colour of a track. fm1-rust, the board support code, only switches the LED of a key on or off. PLAY/STOP alone has two LEDs, a green one and a warm one, which the code calls both red and amber [BSP-PANEL]. The owner asked on 2026-12-25 to use colour if the LEDs can show it.

Even when the launch quantization is finer than a bar, the stop waits for the next bar (proposal). Section 5 of `docs/design/sequencer.md` gives a stop no such rule of its own, so that section has to change if the owner agrees.

On a stopped unit, the key of a clip also starts playback. By Section 5 of `docs/design/sequencer.md`, a launch on a stopped unit waits until playback starts, so that section has to change once the owner confirms this proposal.

On the overview, holding the key of a clip and pressing EDIT opens the clip (OD-66), but pressing the key also launches the clip or, if it plays, asks for its stop. Pressing EDIT while the key is held therefore takes back the launch or the stop that this press asked for (proposal). This works as long as the launch or the stop still waits, which by default lasts until the next bar. The command `CancelLaunch` of `vave-seq` takes back a waiting launch or stop (Section 5 of `docs/design/sequencer.md`). Question 11 in Section 6 asks about the other cases.

A change applies at once, and leaving an editor with HOME never asks for a confirmation. The user can undo it (OD-116). Applying a change does not save the project (OD-59).

### 5.5. Colours

Yellow always means selected or active, so it is none of the four main colours of Section 3.7.

In the step editor of a melody, a louder note is brighter. OD-79 does not say which way the brightness goes. A selected note gets a yellow outline and no yellow fill, so that its own colour still shows its level.

These are the proposed uses of the palette of OD-83. The Radix colours come from its dark set, and using its greys as well is part of the proposal.

| Use | Source | Value |
| --- | --- | --- |
| Behind everything, empty clips, and dark marks on bright shapes | Tokyo Night `bg_dark1` | `#0C0E14` |
| Cards, columns, and step cells | Tokyo Night `bg` | `#1A1B26` |
| Selected cards, buttons, tracks of sliders, and black piano keys | Tokyo Night `bg_highlight` | `#292E42` |
| Text, white piano keys, the line around a playing clip, active mute and solo, and the end marker | Radix `slate12` | `#EDEEF0` |
| Muted text, such as units and the numbers of chops and hits, and the small waveform of the whole break | Radix `slate10` | `#777B84` |
| Whatever is selected or being edited | Radix `amber9` | `#FFC53D` |
| Track 1 | Tokyo Night `red1` | `#DB4B4B` |
| Track 2, and the shades of the sampler | Tokyo Night `green2` | `#41A6B5` |
| Track 3 | Tokyo Night `green1` | `#73DACA` |
| Track 4 | Tokyo Night `magenta` | `#BB9AF7` |
| Notes panned to the left | Tokyo Night `blue` | `#7AA2F7` |
| Notes in the centre | Radix `slate12` | `#EDEEF0` |
| Notes panned to the right | Tokyo Night `red` | `#F7768E` |
| Cells at the playing step | Radix `slate9` | `#696E77` |
| The waveform outside the chop | Radix `slate7` | `#43484E` |

The white for centred notes is the project's reading of "white of piano roll" in OD-83. The owner has seen it beside the grey `slate11` and can still object.

The white is proposed because people with weak green vision can hardly tell that grey from the red of notes panned to the right (colour distance 6). They can tell the white from the red clearly (22). The cost is that a centred note looks a little louder than a panned one of the same level.

Quiet notes that are panned only slightly stay hard to tell apart for colour-blind people. The number at the bottom of the screen, such as R50, is therefore the safe way to read the pan.

No meaning rests on colour alone where a shape or an icon can carry it too. The dark tones in the table are provisional until they are judged on the screen of the unit, whose colours have not been measured.

### 5.6. Black Keys

The black keys do the same on every screen for performing:

| Black keys, from the left | Function |
| --- | --- |
| 1 to 6 | The screen keys (OD-77): the overview with its clips, the mixer, the performance effects, the macros, and two that are free. Only the first two screens are decided. |
| 7 to 10 | Start scenes 1 to 4 |
| 11 | Fill, while the key is held |

A launch or a stop that comes from a scene and still waits makes the light of its clip flash fast on the overview, as in Section 5.4. A scene stops a track by the launch quantization, because OD-131 covers only the key of a clip.

Inside a synthesizer track, including the step editor of its clips, the black keys play notes. To switch the screen from there, the user holds HOME, which leads to the overview (OD-110), and then presses a screen key.

### 5.7. Mixer

The mixer has a column for each track and a row for each of four values: level, pan, and the levels of the two sends.

Each track has four white keys: mute, solo, and a throw for each of the two sends. A throw feeds the track to the send while its key is held. Section 8.2.1 of `docs/design/engine.md` specifies these functions as proposals.

### 5.8. Steps

OD-78 leaves the choice of the knobs open. In every step editor, the screen shows the values of a note while its key is held, and knobs 1 to 4 change its level, pan, engine value, and chance. The other values of a note, which Section 4 of `docs/design/sequencer.md` lists, are on further pages, and the way to them is open (question 22 in Section 6). All four knobs work from the first playable version, because chance moves into it (Section 9 of the same document).

Pressing a key enters a note if there is none. If the note already existed, a short press removes it when the key is released, unless a knob, including SELECT, was turned in the meantime. For a melody note that began at an earlier step, the removal waits for a possible second tap, as described below.

In the step editor of a drum or sampler clip, the key of a step stands for the note of the selected row at that step.

The step editor of a sampler clip works like that of a drum clip, with a row for each chop. It shows only the rows of the chops that the clip uses and the row of the selected chop, because 16 rows would be small.

These proposals complete the step editor of a melody (OD-76):

- Turning SELECT forward advances the selected step and lengthens the notes of held keys, whether they are new or already existed. Turning it back shortens them.
- On the key of a note that began at an earlier step (OD-80), a single tap removes the note, and a double tap splits it at the selected step (Section 4.6). After the first tap, the unit waits about 250 ms for a second one before it removes the note.
- Both parts of a split note keep its values. If there is no room for another note, nothing changes.
- A note that starts at the selected step cannot be split, so a tap removes it at once.
- The view follows the selected step. When OCT+ or OCT- moves the view by 16 steps, the selected step therefore moves with it.

Live recording is another way to enter a melody, and it comes later. Section 6 of `docs/design/sequencer.md` describes both ways, and Sections 5 and 6 of `docs/design/roadmap.md` give their order.

### 5.9. Drawing

The edges of shapes, icons, and text are smoothed. The font is Rubik in two sizes.

- Flash: The font and the icons take about 24 KiB with 4 bits for each pixel (calculated, not measured), and less if the large size holds only digits. They count towards the 528 KiB for code and tables in Section 7.2 of `docs/design/architecture.md`.
- RAM: The firmware builds a smoothed tile completely in RAM before it sends the tile to the screen. A tile of 60 x 60 pixels takes 7,200 bytes at 2 bytes for each pixel (calculated). It counts towards the 40 KiB for audio, USB, and screen buffers in Section 7.1 of the same document.
- Processor: The time for drawing is not measured.

The licence notices ship with the firmware: that of Tokyo Night (Apache-2.0), that of Radix (MIT), and the text of the SIL Open Font License 1.1 for Rubik. Section 2 of `docs/research/prior-art.md` does not list the font licence, so the owner has to approve it before the font is used (question 15 in Section 6).

### 5.10. Effects and Modulators

On 2026-12-24, the owner saw a first sketch of these screens and said: "I'm liking the sketches, and the sounds are good. I will review modulator assignment later". The direction of the screens is therefore welcome. Later that day, the owner decided how to reach and assign the modulators (Section 3.12), how to move between levels (Section 3.1), and how to turn pages (Section 3.13). The other controls on these screens are proposals, and the tables in Section 5.4 list them all.

On the screen of the effects, SELECT chooses a card, and EDIT opens it (OD-109).

The owner has been told of two more changes to the sketch, which are proposals:

- The white keys play the instrument for every kind of track, and SELECT replaces them for choosing a card. The view of the 16 modulators and the page of the steps are exceptions (Section 5.10.2).
- The filter page shows when a modulator moves a value.

#### 5.10.1. Effects of a Track

The screen has four cards in rows: one for each of the three insert slots (OD-6), and one for the two sends (OD-113). A line shows the way of the sound. It runs through a slot that is on, and past one that is off or empty.

The page of an insert shows a curve and up to four values. Knob 4 always switches the insert on and off.

| Insert | Curve | Knob 1 | Knob 2 | Knob 3 |
| --- | --- | --- | --- | --- |
| Filter | The frequencies that pass, with a dot at the cutoff | Type | Cutoff | Resonance |
| Distortion | How the input is bent, and a wave before and after | Drive | Level | Free |

If a modulator moves a value of the filter, the page shows it. ALGORITHM changes the kind of the effect, and PRESETS loads a preset. No page for the sends is drawn yet (question 23 in Section 6).

#### 5.10.2. Modulators

The view of the 16 modulators (Section 3.12) replaces the screen of the sketch with four cards for one track. The project proposes these details, which the owner has been told of and has not confirmed (question 21 in Section 6):

- Tapping LFO inside a track opens the same view, with a modulator of that track selected.
- In the view that stays open, a white key opens its modulator and launches no clip.
- HOME leaves the view.
- On the page of a modulator, a tap on HOME goes up to the view, also if LFO and a white key opened the page.

Each square can show what the cards of the sketch showed: the shape, a dot at the present position, and the number of connections. ALGORITHM changes the kind of the selected modulator.

The switch between unipolar and bipolar (OD-107) has no control yet. Section 5 of `docs/design/modulation.md` still fixes this property for each kind of modulator, so `vave-mod` and the stored format have to change.

Badges with the numbers 1 to 4 mark the modulators on every screen. They have no colour of their own, because the main colours stand for the tracks (OD-72). A badge is white, and yellow when its modulator is selected.

Two pages are drawn. Those of the envelope and of random are not.

| Modulator | Knob 1 | Knob 2 | Knob 3 | Knob 4 |
| --- | --- | --- | --- | --- |
| LFO | Shape | Length of a cycle | Skew | Fade-in |
| Steps | Value of the selected step | Number of steps | Length of a step | Slew |

The second page of the LFO has its rate, its phase, its restart, and the choice between one per track and one per voice. Which knob changes which value is open.

On the page of the steps, the white keys select one of the 16 steps and do not play the instrument. The selected step is yellow, and the playing one is white. The content of the second page of the steps is open.

#### 5.10.3. Assigning a Modulator

Section 3.12 describes the decided way: hold LFO, choose the modulator with ALGORITHM, and turn the knob of the parameter. These proposals complete it:

- Turning the knob sets the amount. Turning the amount back to 0 removes the connection.
- Turning the knob of a parameter that cannot be modulated does nothing. Such parameters are choices, on and off, and the macros (Section 3 of `docs/design/modulation.md`).
- Inside a track, LFO opens the view of the 16 modulators only when it is released, because holding it assigns. If the user has assigned or chosen something in the meantime, the release opens nothing.

On the overview and the mixer, knobs 1 to 4 belong to different tracks, so the project proposes that nothing can be assigned there. OD-108 names no such exception.

While LFO is held, each parameter shows its set value, its present position, and an arrow for each modulator that moves it, with the badge below. More than two modulators on one parameter do not fit yet.

The page with the connections of one modulator (OD-111) is a list, with the target and the amount of each. SELECT chooses a row, and knob 1 changes the amount. All modulators and macros of a track share at most 32 connections (OD-43), so the list has to scroll.

### 5.11. Synthesizer and Drum Kit

The owner saw sketches of these screens and welcomed their direction (OD-138). Only the first page of a hi-hat (Section 3.16) and, provisionally, the choice of an engine (Section 3.17) are decided. The rest of this section is a proposal that the owner has not answered.

The tables use the names of the parameters in Section 7.2 of `docs/design/engine.md`. A knob that is "Free" has no function.

#### 5.11.1. Synthesizer

The first screen has four cards: the waves, the filter, the loudness, and the voices. Knobs 1 to 4 change one main value of each card, in this order. Question 30 in Section 6 asks which values these are, and whether one picture of the whole sound is better.

EDIT opens the first page of the selected card. OCT+ and OCT- then turn through all 8 pages:

| Page | Card | Content | Knob 1 | Knob 2 | Knob 3 | Knob 4 |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Waves | The two waves | `Osc 1 shape` | `Osc 1 width` | `Osc 2 shape` | `Osc 2 width` |
| 2 | Waves | Both waves together | `Pitch` | `Interval` | `Mix` | Free |
| 3 | Filter | The filter | `Filter`, which is its type | `Cutoff` | `Resonance` | Amount of the filter envelope |
| 4 | Filter | The filter envelope | Attack | Decay | Sustain | Release |
| 5 | Loudness | The envelope of the loudness | `Attack` | `Decay` | `Sustain` | `Release` |
| 6 | Loudness | The output | `Level` | `Pan` | `Retrigger` | Free |
| 7 | Voices | Unison | `Voices` | `Unison` | `Detune` | `Spread` |
| 8 | Voices | The glide | `Glide time` | `Glide curve` | `Glide when` | Free |

The synthesizer has no filter envelope of its own, so page 4 shows one of the four modulators of the track. The amount on page 3 is that of its connection to `Cutoff`. An envelope of `vave-mod` also has a hold and a bend (Section 5 of `docs/design/modulation.md`), which stay on the page of the modulator. Question 31 in Section 6 asks whether the envelope may take this place.

#### 5.11.2. Change of the Engine

Three parts of OD-140 do not work with the present design:

- Undo: A change of the engine is a change of a module. The present undo cannot take it back, and such a change can even empty the history (Section 6.3 of `docs/design/sequencer.md`). Undo first needs a way to keep the old module, its connections, and its lanes.
- Shared settings: Each engine is a module with a parameter table of its own, so the firmware has to copy these settings into the new module. Changing a module also removes the connections and lanes to its parameters (Section 8 of `docs/design/modulation.md`), including those to the shared settings.
- Presets: A preset that is saved separately from a project has no design yet (Section 6 of `docs/design/roadmap.md`).

#### 5.11.3. First Screen of the Drum Kit

The screen shows the 8 hits. Hits 1 to 8 are on the first 8 white keys, and the other 8 white keys play the same hits more quietly.

Knob 1 changes `Pitch`, which all hits share. Knobs 2 to 4 change `Pan`, `Choke`, and `Level` of the selected hit, as on its last page (Section 5.11.4).

#### 5.11.4. Pages of a Hit

The pages depend on the `Sample` of the hit, which is a drum model, a recording, noise, or `Off`.

| Kind of hit | Page | Knob 1 | Knob 2 | Knob 3 | Knob 4 |
| --- | --- | --- | --- | --- | --- |
| Kick | 1 | `Tone freq` | `Decay` | `Drive` | `Tone level` |
| Kick | 2 | `Sweep` | `Sweep time` | `Hold` | Free |
| Kick | 3 | `Clk tone` | `Clk decay` | `Clk noise` | `Clk level` |
| Snare | 1 | `Tone freq` | `Decay` | `Drive` | `Tone level` |
| Snare | 2 | `Sweep` | `Sweep time` | `Ratio` | `Balance` |
| Snare | 3 | `Nse tone` | `Nse decay` | Free | `Nse level` |
| Hi-hats | 1 (OD-139) | `Bite` | `Decay` | `Tone` | `Low cut` |
| Cymbal and cowbell | 1 | `Bite` | `Decay` | `Tone` | `Low cut` |
| Cymbal and cowbell | 2 | Free | `Tail decay` | `Main level` | `Tail level` |
| Clap | 1 | `Spacing` | `Bst decay` | `Tone` | `Low cut` |
| Clap | 2 | Free | `Tail decay` | `Bst level` | `Tail level` |
| FM tone | 1 | `Tone freq` | `Decay` | `FM index` | `Tone level` |
| FM tone | 2 | `Sweep` | `Sweep time` | `FM ratio` | `Feedback` |
| Recording or noise | 1 | `Smp pitch`, which is the brightness of noise | `Smp decay` | Free | `Smp level` |
| Every kind | Last | `Sample`, the sound of the hit | `Pan` | `Choke` | `Level` |

- "Kick" and "Snare" stand for all entries of these two kernels. The toms, the rim shots, and the claves therefore have these pages too.
- A hit with a recording or noise also has an FM tone, so the two pages of the tone follow its first page.
- With `Sample` at `Off`, a hit has only the pages of the tone and the last page.

The hi-hats have no page for `Main level`. They have no tail, so it changes their loudness exactly as `Level` does. Choosing a hi-hat by hand sets `Main level` to its default of 0 dB (Section 4.3.2 of `docs/design/engine.md`), but a stored project can hold another value:

- The engine goes on applying the stored value, and opening the pages changes nothing.
- The first turn of `Level`, here or on the first screen, takes the value over. The interface adds it in decibels to `Level`, within the range of `Level`, and sets `Main level` to 0 dB. The loudness therefore does not jump, unless the sum lies below the range.
- If a connection or a lane moves `Main level`, `Level`, or `Sample` of the hit, `Main level` stays as it is, because taking it over could change the sound.

As long as the value is not taken over, no page shows it.

## 6. Open Questions

The owner answers these questions, unless one names another way.

1. Which control changes the octave of the keys in the step editor of a melody, and on other screens with pages where the keys play the instrument? OCT+ and OCT- turn the pages there (OD-112). Section 5.4 proposes to hold HOME and press OCT- or OCT+.
2. Does the overview take up the breakwater of OD-54?
3. Which screens do the screen keys open besides the overview and the mixer? Section 5.6 proposes two more and leaves two free.
4. What do the black keys do in the grid of the sampler, and what in the step editors of drum and sampler clips?
5. How many changes does the undo take back (OD-116)?
6. How does the user edit a scene? Section 5.6 proposes only how to start one.
7. Which modes of OD-34 remain once the levels are fixed, which performance effects are there, and do they get one of the six screens of Section 5.6? The first two parts are question 14 in Section 10 of `docs/design/architecture.md`. The owner has put off the performance effects.
8. Which unit do the values in the editor of a chop have, how large are the coarse and fine steps, and from which zoom on do the values have decimals? A trial on the unit can settle the steps and the zoom.
9. Answered by OD-119 (Section 3.8).
10. Where does the unit store its settings, such as the one of OD-59, and which project was the last one (Section 5.2)? Both belong to no project and need a place in flash. A design for the storage answers this.
11. What happens when the user holds the key of a clip to edit it, and neither a launch nor a stop is waiting when EDIT is pressed (Section 5.4)? This is so on a stopped unit, where the key starts playback and the clip at once. It is also so when a launch does not wait because the launch quantization is off, or when the bar begins before EDIT is pressed, so that the clip has already started or stopped. If a launch or a stop was already waiting, pressing the key has taken it back. Does EDIT then ask for it again?
12. What do EDIT alone and a tap on HOME do on the mixer and the other screens for performing? SELECT chooses a row on the mixer, which has no screen of its own to open. The mixer is on the same level as the overview, so one level up would be the list of projects.
13. Which green and red do the two buttons of Section 4.1 have? The main colours of the tracks include a red and two greens, and they may stand for nothing else (OD-72).
14. What does SELECT do in the step editors of drum and sampler clips while the key of a step is held? Otherwise it chooses the row there.
15. May the firmware contain the font Rubik under the SIL Open Font License 1.1 (Section 5.9)?
16. How does the screen show more than two modulators on one parameter, and what does it show when a connection is refused, for example because all 32 are in use?
17. Do the white keys play the instrument on the screens of the effects and on the page of a modulator, as Section 5.10 proposes, or do they select the cards of the effects, as in the sketch?
18. Answered by OD-114 (Section 3.2).
19. Answered by OD-112 (Section 3.13).
20. Answered by OD-109 and OD-111. EDIT opens a card of the effects and the connections of a modulator.
21. Does the owner agree with the proposed details of the view of the 16 modulators (Section 5.10.2)? If the view was opened inside a track, does a tap on HOME lead back to that track or to the overview?
22. How does the user reach the further values of a note in a step editor (Section 5.8)? OCT+ and OCT- turn the pages of steps there, so they are not free for pages of values.
23. On which screen does the user choose and edit the effect of a send (OD-113)? All tracks share it, so a change on the screen of one track would change the others too.
24. How does the user select a clip on the overview, so that EDIT alone opens it (OD-109)? SELECT selects a track there (OD-73), so for now only holding the key of a clip and pressing EDIT opens a clip.
25. What does EDIT do if the user holds it for long and releases it without pressing OCT- or OCT+?
26. Does the light of a filled clip flash fast while the clip waits for its launch (Section 5.4), or does it stay lit without flashing until the clip starts, as OD-132 says literally? What do the lights of the white keys show while the view of the 16 modulators covers the clips (OD-104, OD-106)? The keys then stand for modulators.
27. What does the key of an empty slot do on the overview? The user also needs a way to open an empty clip, to fill it.
28. Answered by OD-137 (Section 1).
29. What happens when the user presses the key of a playing clip while another clip of the same track waits for its launch? By Section 5 of `docs/design/sequencer.md`, a later launch replaces a waiting one. If a stop does the same, the track falls silent at the bar and the other clip does not start.
30. Does the first screen of a synthesizer show four cards or one picture of the whole sound (Section 5.11.1)? With the cards, which value of each card do knobs 1 to 4 change?
31. May the filter envelope of a synthesizer take one of the four modulators of the track (Section 5.11.1)? If so, which one does it take, does a new synthesizer already have it, and what do pages 3 and 4 show when other modulators use all four places?
32. How does the choice of an engine work in detail (OD-140)? Open are the basic sound of each engine, what happens to connections and lanes, and what the picker shows for the engines that do not exist yet. The first playable version has only one (OD-57).
33. Are hits 1 to 8 on the first 8 white keys, with the same hits more quietly on the other 8 (Section 5.11.3)? How much quieter are they, and does pressing a key also select its hit, as in the grid of the sampler?
34. Does the owner agree with the functions of knobs 1 to 4 on the first screen of a drum track (Section 5.11.3)?
35. Does the owner agree with the pages of the synthesizer and of the hits, apart from the decided first page of a hi-hat (Sections 5.11.1 and 5.11.4)?
36. Does the user have to confirm a new `Sample` on the last page of a hit? Otherwise, each entry that the knob passes on the way sets the values of the hit to defaults (Section 4.3.2 of `docs/design/engine.md`), and the user loses the old settings.

## 7. Security Considerations

The screens show data from stored projects, which are untrusted, such as a project name or the start of a chop. `vave-project` checks this data before use (Section 11 of `docs/design/architecture.md`), so the interface receives only checked values.

A tutorial in the browser would need reports from the firmware over USB (Section 6 of `docs/design/roadmap.md`), and any program on the connected computer could read them. This document does not cover that risk, because no such message is designed.

## 8. References

- [BSP-PANEL] fm1-rust, `fm1/src/panel.rs` and `fm1/src/panel/state.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RADIX] Radix, the palette `radix-ui/colors`, MIT, `https://github.com/radix-ui/colors`.
- [TOKYO] Tokyo Night for Neovim, Apache-2.0, <https://github.com/folke/tokyonight.nvim>.
