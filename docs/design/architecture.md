# Architecture

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-25 |
| Applies to | The firmware as a whole: its features, crates, data flow, and resource budgets |

## Abstract

The firmware is a groovebox of four tracks with break sampling, hybrid drums, and synthesis, in which every parameter of a track can be modulated and automated. Note effects, such as an arpeggiator, change the notes that reach an instrument, mainly the synthesizer. Portable Rust crates hold the audio, sequencing, modulation, and project code and run on a computer as well as on the device. A thin hardware layer connects them to the FM-1. This document records the owner's decisions and proposes a structure and budgets that the benchmark confirms or changes.

## 1. Introduction

Section 3 holds what the owner has decided. Sections 4 to 9 hold proposals, except where they cite an owner decision. A proposal stands until the owner or a measurement changes it.

The facts behind this design are in `docs/research/hardware.md` and `docs/research/feasibility.md`. `docs/design/roadmap.md` gives the order of the work, and `docs/design/device-access.md` the rules for touching a unit.

## 2. Terminology

- block: 128 stereo frames, the unit of work of the audio path. It lasts 2.9 ms.
- control tick: The interval at which modulation and automation are evaluated.
- track: One instrument with its clips, note effects, modulator slots, insert effects, and mixer channel.
- clip: A sequence of steps for one track, which repeats until another clip starts or the track stops.
- scene: For each track, a clip to start, a stop, or no change. A scene can also set the key and the mode.
- insert: An effect in one of the three slots of a track.
- send: An effect that all tracks share, fed by a level per track.
- note effect: A function that changes, adds, or removes notes before they reach the instrument, such as an arpeggiator. It processes no audio.
- scale degree: The position of a note in a scale, counted from the first note of the scale.
- tuning: A table of 12 pitch offsets that repeats at the octave, one for each semitone above the key.
- maqam: A melodic mode of Arabic music. The plural is maqamat.
- note repeats: A note effect that plays a note several times, as a ratchet, a burst, or a Euclidean pattern.
- bouncing repeats: A note effect that repeats a note with the timing of a bouncing ball.
- strum: A note effect that starts the notes of a chord one after another.
- latch: A note effect that holds notes after their keys are released.
- glide: A continuous change of pitch from one note to the next, made by the synthesizer.
- modulator: A source of change over time, such as a low-frequency oscillator (LFO) or an envelope.
- automation: Parameter values that a clip stores per step.
- render: To compute the samples of a block.
- portable crate: A crate that builds for the host and for the device, and touches no hardware.
- hardware crate: A crate that accesses registers, or that depends on one that does.

## 3. Owner Decisions

The owner made these decisions on 2026-12-22, unless this paragraph gives another date. OD-36 to OD-65 and the present forms of OD-4, OD-13, OD-17, OD-32, and OD-43 date from 2026-12-23. OD-66 to OD-83, OD-90 to OD-95, OD-104 to OD-119, and the present forms of OD-6, OD-18, OD-48, OD-59, and OD-60 date from 2026-12-24. OD-130 to OD-144 and the present form of OD-11 date from 2026-12-25.

| Decision | Subject | Content |
| --- | --- | --- |
| OD-1 | Language | Rust for most or all of the implementation, built with pinned versions of the community pi32v2 toolchain |
| OD-2 | Structure | Portable crates for audio, sequencing, modulation, and the project format that run on the host, above a thin hardware layer built on fm1-rust. WaveGraph is the main source to borrow from. |
| OD-3 | Licence | GPL-3.0-or-later. MIT, Apache-2.0, and MPL-2.0 code may be reused. GPL-3.0-only firmware is studied and not copied. |
| OD-4 | Tracks | 4 at most |
| OD-5 | Priority | When not everything fits, depth of sound design comes before the number of tracks and voices |
| OD-6 | Effects per track | 3 inserts, plus two shared sends, which start as delay and reverb (OD-113) |
| OD-7 | Insert types | Compressor, gate, distortion, multiband EQ, ring modulation, and filters |
| OD-8 | Filters | Clean multimode first, then acid or dirty, then comb, formant, and phaser. A ladder filter was not chosen. |
| OD-9 | Mixing | A mixer, and a master chain with EQ, compressor, and limiter. A sidechain for the compressor and the gate is nice to have. |
| OD-10 | Sampler | Streams compressed breaks from flash, with 2 voices that crossfade |
| OD-11 | Tempo of breaks | Chops that keep their pitch, or a record-style speed change. An Akai-style time-stretch is planned as a third way (OD-141). A time-stretch with the FFT unit stays a later experiment (PROP-11). |
| OD-12 | Drum kit | 8 configurable hits, with sampled transients and synthesized tones. OD-63 adds noise. |
| OD-13 | Synthesizer | Virtual analogue first, then FM, then wavetable. OD-57 adds a fourth engine. |
| OD-14 | Modulation | A fixed number of modulator slots per track. Each slot can drive any parameter of that track. |
| OD-15 | Automation | A value per step, with configurable interpolation between steps |
| OD-16 | Notes | Per-note level, pan, and one parameter that depends on the engine |
| OD-17 | Arrangement | Scenes, with a clip chosen per track. OD-56 sets their number. |
| OD-18 | Storage | Several projects, whose number OD-58 sets. The first playable version can save only while playback is stopped. OD-59 says when it saves. Saving during playback is a later feature. |
| OD-19 | Audio format | Stereo, 44.1 kHz nominal |
| OD-20 | USB audio | A stereo master, plus 4 stereo tracks if possible |
| OD-21 | Flash | A balanced split, starting from about 240 KiB for samples |
| OD-22 | Unsafe code | Allowed in hardware crates, with short comments that explain why. Not allowed in portable crates. |
| OD-23 | Processor cores | Effective use of both CPU cores is a goal |
| OD-24 | FFT acceleration | Effective use of the FFT acceleration is a goal |
| OD-25 | Note effects | Instruments, mainly the synthesizer, support note effects on their input: arpeggiator, chords, key and mode selection, custom tunings, note repeats (ratchets, bursts, and Euclidean patterns), strum, randomize/humanize (chance, and variation of timing, velocity, pitch, or timbre per note), and latch |
| OD-26 | Later note effects | Bouncing repeats. Harmonizing to another track, note echo, and bend were not chosen. |
| OD-27 | Glide | The synthesizer supports glide, with a configurable glide curve |
| OD-28 | Recording | The sequencer records notes as played, before the note effects |
| OD-29 | Key and mode | Set for the project, and a track can override them. Drums and breaks ignore them, so all notes can be played there. |
| OD-30 | Tunings | A built-in set. The pitch of each note can be edited on the device and saved with the project. Loading tuning files was not chosen. |
| OD-31 | First maqamat | The ones with quarter tones: Rast, Bayati, Sikah, and Saba |
| OD-32 | Changes within a song | Key and mode can change per scene. A scene sets no tuning (OD-45). |
| OD-33 | Note effects for drums and breaks | The drum kit and the sampler support the rhythm effects only: note repeats, randomize/humanize, latch, and bouncing repeats |
| OD-34 | Interface modes | The user interface has several modes, for example sound design, arrangement and sequencing, and performance. The set is not final, and the details come later. |
| OD-35 | Battery information | The firmware lets a host read battery information over USB, so that an agent can manage charging |
| OD-36 | Clip playback | Clips loop, as in the clip launcher of Bitwig Studio. A launched clip repeats until another clip is launched on the track or the track stops. |
| OD-37 | Number of clips | 4 per track to start with, which is 16 per project |
| OD-38 | Scene without a clip for a track | The track keeps playing |
| OD-39 | Start of the maqam tunings | Plain quarter tones. The user can edit each pitch. |
| OD-40 | Randomness | "Have a per-project randomness seed variable. Freeze it by default, let the user change it." |
| OD-41 | Automation at the end of a clip | "Have one 'phantom step' at clip end" that lets the user choose how automation goes from the end of the loop to its beginning |
| OD-42 | Value on a step | It replaces the value of the knob. No mode adds the two. |
| OD-43 | Amount of modulation | 32 connections and 4 macros per track. OD-55 replaces the former number of 8 modulators. |
| OD-44 | Modulator types | LFO, envelope, steps, and random first. An envelope follower comes later and has to accept the signal of another track as its source (sidechain). |
| OD-45 | Place of the tuning | "Tuning should only be a note effect, applied per track." The project and its scenes set no tuning. |
| OD-46 | First playable version | It includes glide, besides one looping clip per track with values per step. Swing, live recording, and the external clock come right after it. |
| OD-47 | Glide curves | Two to start with: an even slide, and one that starts fast and settles slowly. An adjustable curve comes later. |
| OD-48 | Screens and controls | Planned with the owner. The planning began on 2026-12-24 at the owner's request, before the first flash of this project's firmware. |
| OD-49 | Break tracks | At most one track of a project uses the sampler |
| OD-50 | Sounding drum hits | At most 4 hits of a drum kit sound at the same time. The owner said "less than 8 at a time (e.g. 4)", and 4 is the value chosen from that example. The kit keeps its 8 configurable hits (OD-12). |
| OD-51 | Longer control tick | "Option 1 sounds good if we need it." A control tick may last 64 frames instead of 32 if the load does not fit otherwise. It stays at 32 until a measurement on the unit shows that the load does not fit. |
| OD-52 | Drum tracks | At most 2 tracks of a project use the drum kit. The owner said "you may also limit to 1 or 2 drum tracks", and 2 is the value chosen. 1 is also accepted if the load does not fit otherwise. |
| OD-53 | Name of the project | "tetrapod", also in code. The names in the code and the documents change together in one separate commit. |
| OD-54 | Theme | The number four: "we have four of each thing: tracks, modulators, clips, synth engines, etc." An idea with open details is that the user interface shows tetrapod wave breaker blocks, perhaps single ones in 3D, and perhaps a breakwater on which animated sound waves break. The planning of the screens (OD-48) takes it up. |
| OD-55 | Modulators per track | At most 4, in place of the 8 of OD-43. This is an agent's reading of the message in OD-54. The owner was told of it and did not object. |
| OD-56 | Number of scenes | 4 per project |
| OD-57 | Synthesizer engines | Four: virtual analogue, FM, wavetable, and physical modelling as the fourth. The first playable version has only the virtual analogue one. |
| OD-58 | Number of projects | "4. Let's repurpose the extra space elsewhere". Section 7.2 proposes a use for the space. |
| OD-59 | Saving | When the user asks for it, and by default when the user opens another project while the open one has unsaved changes: "auto-save by default, but have a global setting that can be toggled so that saves ask for confirmation." For the moment of the save, the owner chose the answer "Save when opening". Looking at the list of projects saves nothing, and the music goes on. Stopping playback never saves. |
| OD-60 | Start of the unit | The user chooses the project from a list at power-on. No saved project opens by itself. If no project is saved, the unit skips the list: "if there are no projects saved, perhaps we skip that". It then starts with an empty project, until the owner has made a demo project: "Demo project. I will make it, once we have exporting. For now: empty." |
| OD-61 | Names | Only projects have names, of at most 12 characters. A track shows its instrument, and a clip or a scene its number. |
| OD-62 | End of a replaced drum hit | It rings down (PROP-18) and does not go on for a full fade. The paragraphs after this table quote what the owner heard. They accepted the ring-down of the present kernel on 2026-12-24. |
| OD-63 | Noise in drum hits | Noise is a choice in the parameter that selects the recording of a hit, so a hit has a recording or noise beside its tone, and never both. For noise, `Smp level` sets the level and `Smp pitch` the brightness. Each hit also gets three parameters: a separate decay for the recording or noise, the FM feedback of the tone, and a choke for hi-hats. The owner answered "Yes, sounds good" to this proposal. |
| OD-64 | Format of the breaks | Mono, in 3 bits per sample at about 22.05 kHz: "mono is fine for the breaks. just sum their channels" and "i think 3 bit is acceptable for all 3. sample rate matters way more". The paragraphs after this table describe the tests, and two ways to save space that are not used. |
| OD-65 | Breaks in the firmware | 11 bars from 6 breaks: 3 of the Amen, 2 of Think (the one with the voices and one with drums only), 2 of Soul Pride, 2 of Hot Pants, 1 of Apache, and 1 of Funky Drummer. Which bars of each recording are used is an agent's choice, except for Think. The owner has not judged the cuts yet. |
| OD-66 | Levels of editing | Holding a thing and pressing EDIT opens the editor of exactly that thing, on the whole device. The owner said, with corrected spelling: "Yeah. Definitely. Keeping that kind of pattern will help a lot with navigating the dense feature set." OD-109 and OD-110 replace the former second part, by which EDIT alone went back up one level. |
| OD-67 | Help text | None on the screen: "All of the help text can go. Screen real estate matters. Help text can go in web docs." |
| OD-68 | Grid of the sampler | The screen shows only a 4 x 4 grid of the 16 chops, as small waveforms with the numbers 1 to 16. "Press a key: highlights & auditions the chop it corresponds to." |
| OD-69 | Editor of a chop | A screen of its own, which shows only the start, the end, and the waveform. Knob 1 moves coarsely, knob 2 moves finely, knob 3 zooms, knob 4 scrolls "without changing zoom or start point", and PRESETS changes the break. When the view is zoomed in closely, the values have decimals. |
| OD-70 | Way to the projects | A tap on HOME in the overview (OD-110). This replaces the former way, which was to hold HOME and press EDIT. |
| OD-71 | Overview | "we should have the four tracks with, as squares, bigger squares, and each has four nested squares that represent the clips, so that the home screen also serves as a clip launcher." About the clips: "They should show a clockwise motion when playing that indicates progress though the clip". The motion is a line along the border of the clip, which the owner preferred among the drawings: "I think i like c2 more." |
| OD-72 | Colours | The four main colours stand only for the tracks, on every screen. The sampler tells the breaks apart by shades of the colour of its track. The notes of a melody are an exception (OD-81). |
| OD-73 | Track selection on the overview | With the SELECT knob: "you don't need the black keys to be selecting tracks. That's what the select knob is for." |
| OD-74 | Step editor of a drum clip | "Show all drum hits on the sequencer, with track selection using the select knob. Then selected instrument lets you use white keys to insert hits." An agent reads "track" here as the row of a hit, which the SELECT knob chooses. |
| OD-75 | View of the step editor | OCT+ and OCT- move the view by 16 steps. The owner said, with corrected spelling: "Oct +/- let you move 16 notes right / left in the sequencer clip". |
| OD-76 | Step editor of a melody | All 27 keys are piano keys: "this screen should definitely be an exception to the Black Keys rule. Since when we're putting in melodies like on the piano roll, really we're going to want to be able to play piano keys like piano keys." They enter notes at the selected step: "we should be able to press keys to input notes at the currently selected step, and if we press and hold those keys and advance the step, keys stay held through multiple steps." For the way to advance, the owner suggested a knob: "Advancing steps could be done with a knob." |
| OD-77 | Screen keys | The first six black keys switch between the screens that matter most for performing, among them the overview and the mixer. A tap switches to the screen of the key, and holding the key shows the screen until it is released. About this proposal the owner said: "Your ideas for both the screen keys and the clickable browser thing are approved both sound good." The other screens are open. |
| OD-78 | Values of a note in the step editors | They belong to each note (OD-16), and knobs change them while the note is held: "you can press and hold on a note, either that you just created or that already is on the step that you are currently at, and for that specific note, you can change the volume, the pan of the note if possible, and the other note-based parameters. They shouldn't be per-step, they should be per-note." |
| OD-79 | Colour of a note in a melody | The owner said, with corrected spelling: "The colour of notes that are input should be lighter or darker depending on the selected note volume". |
| OD-80 | Key of a lasting note in a melody | If a note began at an earlier step and still lasts at the selected one, its key means that note. An agent proposed this, and the owner answered "you were correct". |
| OD-81 | Pan of a note in a melody | The hue of a note shows its pan, with the same colours for all tracks. The owner said, with corrected spelling: "We don't need to have distinct colour palettes for the piano rolls for each different track that's just going to be confusing. Instead, we should have the same colour palette for notes, visualizing pans on the track." |
| OD-82 | Shapes | Larger shapes are rounded, and the notes in the piano roll are not: "less blocky graphics, more round edges on larger interface screens. So, not individual notes in the piano roll. Those should be rectangles like you have them, but like the squares that you have in the clip launcher could be rounded, for example." |
| OD-83 | Palette | Tokyo Night for the dark surfaces, the four tracks, and the pan, and Radix (`radix-ui/colors`) for the yellow of the selection and the white tones. The owner chose from six drawn palettes: "Tokyo with radix for the yellow and white tones (e.g. white of piano roll) is good". They also said that the aesthetics need "a lot of refinement", so the look is not final. |
| OD-90 | Name of the instrument for breaks | Sampler: "This instrument should really be called a sampler" |
| OD-91 | Chops of a sampler | 16 for each track, one for each white key. The chops of one track may come from different breaks: "Yes, mix breaks". The user sets them by hand: "When chopping a break, I'll set the start point graphically from the waveform, then fine-tune it" (spelling corrected). |
| OD-92 | Start and end of a chop | Each chop has both. The owner asked for an editor that "lets you edit chop start and end, and also to change the break source" (spelling corrected). An earlier answer was that a chop stops at the next start point. |
| OD-93 | Drum models | The drum kit has separate models for the drums of the Roland TR-808 and TR-909, beside the tone of OD-12 and the noise of OD-63. The owner accepted their sound: "The new 808 and 909s sound very good". The hi-hats and cymbals of the 909 stay recordings, and the LinnDrum is next in priority. The paragraphs after this table quote the owner. |
| OD-94 | Voices under overload | A direction and not a decision on details: "If we're running into computing power constraints under extreme conditions, rather than ordinary conditions, consider the idea of using a voice stealing scheme where the least recently triggered voice is just cancelled and swapped out for anyone." Section 10.1 of `docs/design/engine.md` proposes the details. |
| OD-95 | Last voice of a track | Under overload, the last voice that still sounds on a track goes last: "Yes, last on the track." Section 10.1 of `docs/design/engine.md` proposes what this means for chords, held notes, and releases. |
| OD-104 | Preview of the modulators | While LFO is held on the overview, the 16 squares of the clips show the four modulators of each track instead, "in a way that's not overly cluttered but is informative". "When released after a hold, nothing happens." |
| OD-105 | Direct way to a modulator | On the overview, holding LFO and pressing a white key opens the modulator of that key. The 16 white keys stand for the 16 modulators, four for each track. |
| OD-106 | Selecting a modulator | Tapping LFO on the overview keeps the view of OD-104 open, with a yellow outline on one of the 16 modulators. SELECT moves the outline through all 16, and SEL or EDIT opens the modulator. |
| OD-107 | Unipolar and bipolar modulators | Each modulator can be switched between the two on its own screen. A unipolar one moves a parameter by the chosen amount in one direction, positive or negative. A bipolar one takes the set value as the midpoint and moves the parameter in both directions. |
| OD-108 | Assigning a modulator | On the screen that shows the parameter, the user holds LFO and turns one of knobs 1 to 4. While LFO is held, ALGORITHM chooses which of the four modulators is assigned. |
| OD-109 | HOME and EDIT | HOME goes back up one level, and EDIT opens whatever is selected: "I am thinking that we may want to use home as the back button instead of edit. I think that is more intuitive and instead edit should allow us to go one screen down the hierarchy depending on what we have currently selected or highlighted in the UI". The owner added: "I need to think more about the details". Holding a thing and pressing EDIT still opens exactly that thing (OD-66). |
| OD-110 | Tapping and holding HOME | A tap goes up one level, and in the overview it opens the list of projects. Holding HOME leads straight to the overview. The owner chose this from the answers that an agent offered. |
| OD-111 | Connections of a modulator | On the screen of a modulator, EDIT opens "a page screen that shows all of the current assignments for that modulator". |
| OD-112 | Pages | "When we are on page screens, I think we should use the octave minus and plus buttons to move forward and backward between pages." In a step editor, a page is 16 steps (OD-75). |
| OD-113 | Sends | The two effects that all tracks share are called sends, and they need not stay fixed: "Those could be modifiable effects slots or perhaps chains". From the answers that an agent offered, the owner chose one free effect per send, with delay and reverb at the start. |
| OD-114 | Names under icons | None. An agent asked about icons that are hard to guess, and the owner chose "No names". |
| OD-115 | Breaks in the public firmware | The public firmware comes preloaded with the breaks (OD-65), with a disclaimer, "at least for an initial release". |
| OD-116 | Undo and redo | Holding EDIT and pressing OCT- undoes one step, and OCT+ redoes it. An agent concludes that EDIT has to act when it is released, and that it opens nothing if OCT- or OCT+ was pressed in the meantime. |
| OD-117 | A chord on a sound with one voice | "Last played, tiebreak highest, no setting". The last note played wins, and among notes that start together the highest. |
| OD-118 | Switching projects without stopping the music | The memory for a second project is reserved now, and the feature is built later. The owner chose this from the answers that an agent offered. |
| OD-119 | Instruments of the empty project | Drum kit, sampler, synthesizer, and synthesizer, on tracks 1 to 4 |
| OD-130 | Light of a playing clip | The light of its white key flashes: "When a clip is played [...] that clips key should have its light flash to indicate that it's playing." |
| OD-131 | Stopping a clip with its key | "when a clip is playing if I press that clip's white key again, it should stop at the start of the next bar." |
| OD-132 | Light of a clip that does not play | "clips that are not playing but are populated [...] should show with a solid lit white key." |
| OD-133 | Where the owner judges the interface | On the unit: "Ultimately, it's going to be easier for me to test out the UI on the device itself. So the phone UI, while useful, should not be relied upon, at least for my own evaluation". The phone UI is the published page of the interface. |
| OD-134 | Chops on the page | The sampler of the published page shows filled chops: "it would be very helpful for the brakes in the sampler to be populated". The owner means the breaks. |
| OD-135 | Cymbal of the 808 | The owner accepted its sound in the drum kit: "808 cymbal is bang-on." |
| OD-136 | Playing without a computer | The build with sound can be unplugged from the computer and played: "I want it to be possible for the version with sound to simply be unplugged and played with." It therefore has no keep-alive timer. |
| OD-137 | Recordings on the page | The published page may hold the real recordings of the breaks: "Real recordings may go [...] on the public page." These are the breaks of the firmware (OD-65), in the interface that can be played from the phone. |
| OD-138 | Screens of the synthesizer and the drum kit | The owner welcomed the direction of the sketches, with one exception: "The screens look pretty good, except for high hat body. It is not clear what the screen is showing". This decides no detail of the other screens. |
| OD-139 | First page of a hi-hat | Two pictures side by side. The left one is the wave that dies away, above knob 1 for the bite and knob 2 for the decay. The right one is a filter curve, above knob 3 for the tone, which moves the peak, and knob 4 for the low cut, which moves the edge. What the low cut removes turns grey. The owner chose this from two new versions: "B looks good". |
| OD-140 | Choosing a synthesizer engine | Provisional. The owner said about the way described here: "That way of choosing sounds like a decent start. I will come back to it later". Turning ALGORITHM on the first screen of a synthesizer track opens a picker with four pictures, one for each engine of OD-57. SEL confirms, and HOME cancels. The settings that the engines share stay, such as the envelope of the loudness and the glide. The settings of the new engine start with a good basic sound. Undo should bring the old engine back. A preset brings its engine with it. |
| OD-141 | Akai-style time-stretch | "Definitely add akai style stretching to the plan". The owner answered an agent's offer: the sampler cuts a break into short pieces and repeats or skips them, so the tempo changes and the pitch stays. The offer described the sound as metallic and grainy, as known from jungle, and made the stretch a third choice of the sampler's parameter `Speed`. Section 4.2.6 of `docs/design/engine.md` proposes details and lists what its design still has to settle. |
| OD-142 | Android app | The owner asked: "could we feasibly make an android companion app with similar function to the web app. And with the ability to record live sessions to phone storage?" An agent proposed to build the web tool first, then to make the app from it, and to add the recording once the firmware has stereo USB audio. Asked whether to add it to the plan that way, the owner answered: "Sure". Section 6 of `docs/design/roadmap.md` describes the app. |
| OD-143 | Sound of the time-stretch | The owner heard examples of the stretch of OD-141 on the Amen break and said: "The time stretching sounds good". This decides none of its details. |
| OD-144 | Engines and features of the sampler | Wanted on the condition that they fit. The owner asked to "consider what other sampler features / engines we might want to include". An agent proposed four sampler engines, which are ways of playing a chop, and a list of features. The owner answered: "Yeah, if that all fits, it sounds great" (spelling corrected). Section 4.2.7 of `docs/design/engine.md` describes them and estimates what fits. |

The owner was also offered four as the number of connections, inserts, and drum hits, and did not choose it. The 32 connections (OD-43), 3 inserts (OD-6), and 8 configurable hits (OD-12) therefore stay. On 2026-12-24, the owner asked to consider a fourth insert if computing power is left (Section 6 of `docs/design/roadmap.md`).

For OD-62, the owner compared the full fade, a ring-down, and a hard cut on 2026-12-23, in blind files with a deep kick, hi-hats, a full kit, and an exposed kick. They said: "1, 3 and 4 sounds fine. 5 has some weird misalignment with the kick top and body". File 5 is the exposed kick, which plays three times. An agent asked in which parts of file 5 they heard the misalignment, and offered the answers all three, only part 1, only part 2, and only part 3. They said: "All three sound like there is an echo or something on the kick body. Part 2 has an extra out of place click". Part 2 was the hard cut. An agent reads the echo as the quiet second kick of that example, which the owner has not confirmed.

On the same day, the owner heard a blind file with a cowbell, a rim shot, and high toms, once with the full fade and once with the ring-down of commit `83a3ff2`, which read only the last 32 samples of a hit. That commit is not on `main`. About both parts they said, with corrected spelling: "They sound a bit weird, but I can't hear any thump. I think I just need to get you some reference samples". The kernel was changed again after both tests.

On 2026-12-24, the owner heard the present kernel in another blind file. A quiet hi-hat replaces a kick, a low tom, a snare, and two FM tones at a ratio of 1 (196 Hz with an index of 0.3, and 262 Hz with an index of 0.5), each at three different moments. The first three are recordings of drum machines. Part 1 was the ring-down and part 2 the full fade. The owner said: "The cuts all sound fine".

For OD-64, the owner compared four versions of the Amen, Funky Drummer, and Think at 165 BPM on 2026-12-23, in a blind file: the original, 4 bits at 22.05 kHz, 4 bits at 16 kHz, and 3 bits at 22.05 kHz. They found 3 bits "a bit muddy" for the Amen and acceptable for the other two, and 4 bits at 16 kHz acceptable for the Amen and muddy for the other two. After listening again they said: "ok, i think 3 bit is acceptable for all 3. sample rate matters way more". The 3-bit version of that test used the distances and the index changes of the 3-bit form of IMA ADPCM. The present format has others, which give less noise (Section 4.2.1 of `docs/design/engine.md`), and the owner has heard it in the later tests of 2026-12-24, which have no comparison with the original.

After the first test, the owner allowed another way to save space: "you are permitted to cut space by resampling the slower breaks to a faster tempo (e.g. 135 bpm)". This stores a slow break at a lower rate. When an agent offered to cut the tails of the slices instead, they said: "trimming the tails is clever. I like it". The lower rate is not used, because the breaks of OD-65 fit without it (Section 7.2).

On 2026-12-24, the owner compared whole slices with three ways to cut the tails, in a blind file with Think and Funky Drummer. They said: "1st of the first break, and 2nd of the second are the only that have zero audible choppiness". Both were the whole slices, so slices stay whole.

In another blind file on that day, the Amen and Funky Drummer played plain, with noise shaping, with more treble, and with both. The owner said: "maybe 2nd sounds a bit better". For both breaks, the second version had shaping of 0.5 and no added treble. Breaks therefore use this setting. The preference is weak.

For OD-65, the owner said on the same day: "3 from amen, 2 from think (woo yea, and drums only)", and later: "you can drop tighten up. i want a second hot pants bar though". The second answer was to a list with 2 bars of Soul Pride and 1 each of Apache, Hot Pants, Funky Drummer, and Tighten Up, beside the bars of the Amen and Think, so it settles the breaks and the number of their bars. On the bar of Think with the voices they said that its loop is better without the end of the voice at its start: "the tail of the woo sounds weird on the kick when not continuing a loop". Every recording is therefore cut so that its start holds only its own sound.

About the first set of these cuts, the owner said on 2026-12-24: "loops are smooth. Some might be slightly off time (like 2nd loop starts a bit too early)". The second recording was the bar of Think with the voices, whose loop was 9.9 ms too short. Section 7.2 gives the corrected cuts, which the owner has not judged yet.

For OD-93, the owner compared a first set of sounds from the FM tone and noise with recordings of both machines. On 2026-12-24 they said: "some of the 808 sounds are quite off. consider: could we use several different synthesis engines for different drum hits (e.g. kicks vs snares vs cymbals)? is there compute budget for more accurate emulation of the 808 and 909?" They added that otherwise fewer recordings and better 808 and 909 drums may be the better choice.

About the recordings they said on the same day: "cymbal samples for the 909 sounds good. linndrum takes priority after 808 and 909." After hearing the models beside the originals, they said: "The new 808 and 909s sound very good". This accepts the use of separate models. The owner was also asked whether the 808 clap, closed hi-hat, and cymbal should be recordings, and named no exception. That the clap and the closed hi-hat are therefore synthesized is an agent's reading and not a decision. The owner decided on the cymbal later, as the next paragraph says.

The owner then compared the 808 cymbal with the recording again and said: "The tail is what really sounds different". On 2026-12-24 they heard four versions beside the recording and chose version a, a corrected synthesis: "A sounds pretty close. Just needs to be louder on the attack". The others were the model of that time, a synthesized attack with a looped recording, and a recording that was cut short. Version a then got a louder attack. The owner heard it beside the recording on the same day and accepted it: "808 cymbal is bang-on. nice". Section 4.3.1 of `docs/design/engine.md` describes the chosen version.

Sections 4.3.1 to 4.3.4 of `docs/design/engine.md` propose the design.

For OD-94, the owner compared three ways to end a stolen synthesizer voice on 2026-12-24, in blind files. In each file, one take ends the voices in the ring-down of OD-62, one with a hard cut, and one with a fade over 256 frames, which lets the old voice go on under the new note:

| File | Sound | Take 1 | Take 2 | Take 3 |
| --- | --- | --- | --- | --- |
| 1 | Loud low saw through a dark filter | Ring-down | Fade | Hard cut |
| 2 | Two loud low saws through an open filter | Fade | Ring-down | Hard cut |
| 3 | Pad chords that lose their oldest note | Ring-down | Hard cut | Fade |
| 4 | Line in which each pluck is stolen by the next one | Ring-down | Hard cut | Fade |

They said: "1: take 3 clicks / 2: 3 clicks / 3: maybe 2 clicks. Not super clear / 4: no clicks, last take sounds louder". An agent reads the answers for files 2 and 3 as takes 3 and 2. The takes that click are then the hard cut each time, and the owner named no fault of the ring-down. The louder take of file 4 is the fade. Its peak is 0.15 dB higher, and its mean level is the same (measured). The owner judged the sound and did not choose a method. Section 10.1 of `docs/design/engine.md` gives the choice of this project.

`docs/design/interface.md` describes the screens, controls, and look of OD-66 to OD-83, OD-104 to OD-114, OD-116, OD-119, OD-130 to OD-134, and OD-137 to OD-140 and the question of OD-59, and holds the proposals and open questions for the rest of the interface. `docs/design/project-format.md` proposes the details of OD-58 to OD-61. `docs/design/sequencer.md` proposes the details of OD-40 and OD-41 in its Section 4, and those of OD-45 in its Section 8. PROP-18 proposes what happens to a fifth hit (OD-50) and how the replaced hit ends (OD-62). Sections 4.3 and 7.2 of `docs/design/engine.md` propose the details of OD-63, such as the seed and the level of the noise, the choke groups, and all ranges and defaults.

OD-117 replaces the rule that the lowest note of a chord stays on a sound with one voice, so the engine has to change. If a sound has several voices but fewer than the notes of a chord, the same rule could choose the notes (proposal).

The methods for the goals OD-23 and OD-24 are proposals: PROP-4 for the cores, and PROP-11 for the FFT acceleration. The design for OD-25 to OD-33 is also a proposal, in PROP-12 to PROP-16 and Sections 6.5 to 6.7, and so is the design for OD-35, in PROP-17.

## 4. Crates

Project Status of `AGENTS.md` says which crates exist. The names of crates that do not exist yet are proposals.

| Crate | Kind | Content |
| --- | --- | --- |
| `vave-dsp` | Portable | Oscillators, noise, drum models, filters, envelopes, a limiter, delay lines, codecs, and ramps |
| `vave-mod` | Portable | Parameters, modulators, and automation curves |
| `vave-engine` | Portable | Instruments, effects, voices, tracks, mixer, and master chain |
| `vave-seq` | Portable | Clock, steps, clips, scenes, note effects, and tunings |
| `vave-ui` | Portable | The screens, the meaning of the controls, and the pictures |
| `vave-demo` | Portable | The simple sounds with which the interface is tried out |
| `vave-web` | Host tool, for a browser | The interface and these sounds as a WebAssembly module, and the page that shows them |
| `vave-project` | Portable | The project format, its versions, and its validation |
| `vave-hal` | Hardware | The interface to fm1-rust, the core mailbox, flash ranges, and the FFT unit |
| `vave-recovery` | Portable | The decisions of the recovery core, as state machines |
| `vave-recovery-core` | Hardware | The recovery core, a program linked on its own and embedded in the firmware image |
| `vave-firmware` | Hardware | The binary: start-up, scheduling, screen, controls, and USB. Its package also holds the test binary `vave-dsp-check`, which runs the test kernels as target code, and `vave-prototype`, which runs the interface in the emulator only. |
| `vave-kernels` | Portable | Test kernels that the host and the target both run, the log contract between the images and the runner, and the portable parts of the benchmark: the full load, the cases, the statistics, and the records |
| `vave-samples` | Host tool | The program that turns WAV files into compressed samples |
| `vave-unit` | Host tool, for Linux | The program on the Raspberry Pi 2 that sends messages to the unit and decodes its answers and the records in RAM |
| `tools/vave-emulator-runner` | Host tool, in its own workspace | Boots images in the emulator and checks their audio, their log, the recovery functions, the clock switch, and the status message |

Section 4 of `docs/design/device-toolchain.md` specifies `vave-dsp-check`, `vave-kernels`, and the runner. `docs/design/recovery-core.md` specifies the two recovery crates, and `docs/design/clock-and-status.md` specifies the clock switch and the status message in `vave-firmware`. Section 9 of `docs/design/flash-gate.md` specifies `vave-unit`, and Section 4.2.1 of `docs/design/engine.md` the formats that `vave-samples` writes. `docs/design/engine.md` specifies `vave-engine`, which also uses `vave-seq`. `docs/design/interface-code.md` specifies `vave-ui`, `vave-demo`, `vave-web`, and `vave-prototype`.

Dependencies point downwards only. `vave-dsp` and `vave-recovery` depend on no other crate of the project, `vave-engine`, `vave-seq`, `vave-project`, and `vave-ui` use `vave-mod`, which uses `vave-dsp`, `vave-ui` also uses `vave-seq`, `vave-project` also uses `vave-seq` and `vave-engine`, and its example `vave-dsp`, and only `vave-firmware` depends on `vave-hal`. `vave-recovery-core` and `vave-unit` use `vave-recovery`, and no firmware image contains `vave-unit` or `vave-samples`, which uses `vave-dsp`. `vave-firmware` embeds the linked program `vave-recovery-core` and takes the interface to it from `vave-recovery`. `vave-kernels` and `vave-firmware` use `vave-dsp`, and `vave-kernels` also uses `vave-mod`, `vave-seq`, `vave-engine`, and `vave-project`. The runner uses `vave-kernels`, and `vave-firmware` uses it only with its feature `emulator-log`. `vave-demo` uses `vave-dsp`, `vave-engine`, `vave-mod`, `vave-seq`, and `vave-ui`. `vave-web` uses `vave-demo` and `vave-ui`, and so does `vave-firmware` with its feature `emulator-prototype`. Until `vave-hal` exists, `vave-firmware` depends on `fm1`, the board support crate of fm1-rust, directly.

Portable crates use `no_std` and allocate nothing. They take buffers and tables from their caller, so the same code runs in a host test, in the emulator, and on the unit.

## 5. Proposals

| Proposal | Subject | Content | Settled by |
| --- | --- | --- | --- |
| PROP-1 | Block | 128 frames, as in most FM-1 firmware | Benchmark |
| PROP-2 | Control tick | 32 frames, which is 0.73 ms, with ramps between ticks. OD-51 allows 64 if the load does not fit. | Benchmark and listening |
| PROP-3 | Clock | 320 MHz at first, set by the firmware at start-up because the V15 bootloader hands over 360 MHz, and M-Bootloader 3.1 does too according to its source code (`docs/design/clock-and-status.md`) | Stability test of this unit |
| PROP-4 | Cores | CPU0 runs interrupts, USB, screen, controls, sequencing, and note effects. CPU1 renders. CPU0 takes over part of the rendering if CPU1 is too full. | Benchmark |
| PROP-5 | Budget | The slowest block of the heaviest supported project uses at most 80% of a block, which is 2,320 us, on each core | Owner |
| PROP-6 | Fallback | If CPU1 fails its checks, CPU0 renders with fewer voices | Benchmark |
| PROP-7 | Sample arithmetic | `f32` inside the engine, converted to Q23 at the output. WaveGraph's effects work in Q23, so reusing them needs conversions or a change to this proposal. | Benchmark |
| PROP-8 | Codec | Breaks in 3 bits (OD-64), in blocks of 192 bytes with the step sizes of IMA ADPCM and with distances and index changes of their own. Drum hits in 4-bit IMA ADPCM, in blocks of 256 bytes (Section 4.2.1 of `docs/design/engine.md`). | Listening test of drum hits in 3 bits |
| PROP-9 | Rate of the samples | 21.82 kHz for the breaks of OD-65, so that they fit in 176 KiB. 22.05 kHz by default for drum hits, and 44.1 kHz per sample. | Owner, and listening |
| PROP-10 | Interpolation | Hold, linear, and smooth, chosen per automated parameter in a clip | Owner |
| PROP-11 | FFT unit | Spectrum display first, then a test for a time-stretch that uses the unit. The stretch of OD-141 does not use it. | Benchmark |
| PROP-12 | Note effects | A chain per track in a fixed order, between the note sources and the instrument (Section 6.5) | Owner |
| PROP-13 | Pitch | A scale degree or a note, plus a fine offset, from the first version of the project format and the engine interface (Section 6.6) | Design document of `vave-project`, before M6 |
| PROP-14 | Tuning | 12 offsets per octave, one per semitone above the key that the track uses, so that intervals can be unequal (Section 6.6) | Owner |
| PROP-15 | Precedence of key and mode | The setting of a scene replaces that of the project, and a track override wins over both | Owner |
| PROP-16 | Change of key, mode, or tuning during a note | A sounding note keeps its pitch, and the next note uses the new setting | Owner |
| PROP-17 | Battery information | A SysEx request that the main loop answers, outside the recovery core. The answer holds the battery count and the raw supply flags of the chip. No charging signal is confirmed (Section 8 of `docs/research/hardware.md`), so it does not say whether the unit charges. Section 4 of `docs/design/clock-and-status.md` specifies the message. | Owner, and a test of the charging signal on the unit |
| PROP-18 | Fifth drum hit | It takes the place of a sounding hit: the same hit of the kit if it sounds, then the quietest, then the oldest. No hit is too young for this. A hit is dropped only if another one replaces it in the control tick in which it would start. The replaced hit stops, and one ring-down for each kit goes on from its last 64 samples and dies away over a few milliseconds (OD-62, and Section 5.6 of `docs/design/engine.md`). | Owner, and listening |

The ring-down of PROP-18 holds the sum of all hits that were replaced, so a kit needs memory for 4 hits only. All 4 can be replaced in the same tick. `RingDown` of `vave-dsp` applies the gains that a hit had in its last frame. On the unit, the fade that it replaces took 16 to 18% of the slowest block of the full load (Section 2.2.2 of `docs/research/hardware.md`). Section 5.5 of `docs/design/benchmark.md` estimates the cost.

The battery check in Section 8.1 of `docs/design/device-access.md` uses the answer of PROP-17. The request is in the message list in Section 6.2 of that document, as a proposal. Stock firmware does not answer it.

## 6. Audio Path

### 6.1. Flow of a Block

1. CPU0 advances the sequencer by one block and passes the notes from the sequencer, the keys, and MIDI through the note effects of their track. It collects the resulting note events and the automation and control events with their frame offsets.
2. CPU0 writes a job with the events, a job number, and a check word into the mailbox, and signals CPU1.
3. CPU1 checks the job. It runs only a job whose check word matches and whose number is the next one.
4. For each track, CPU1 evaluates modulation at each control tick, renders the voices, and runs the three inserts and the channel level and pan.
5. CPU1 mixes the tracks and the sends, runs the master chain, and writes the output block with its own check word.
6. The audio interrupt on CPU0 copies the block to the DMA buffer. If no valid block is ready, it writes silence with a short fade and counts the miss.

The check words exist because some units misread shared RAM on CPU1 (Section 9 of `docs/research/hardware.md`). They protect the exchange and not the audio state inside CPU1.

### 6.2. Parameters

Each parameter has a base value that the user sets. While a clip automates the parameter, the automation value replaces the base value (OD-42). At each control tick, the note values and the modulation are added to that value, and the result is limited to the range of the parameter. `docs/design/modulation.md` specifies the order and the arithmetic.

A modulator slot holds one modulator. A connection carries its output to a target with an amount, and one slot can have several connections. Any numeric parameter can be a target, because all parameters of a track are in one indexed table. Choices, such as a filter type, are automated by steps and not modulated (proposal). A ramp carries each audio-rate parameter to its next value.

### 6.3. Effects

Reverb and delay exist only as sends, because four copies do not fit in RAM. An insert that needs a delay line, such as the comb filter or the phaser, gets a small fixed buffer per slot. The slot sets the upper limit of any effect's state, so an effect that needs more does not become an insert.

Each send will hold one free effect (OD-113). This replaces the fixed delay and the fixed reverb of the engine and the stored format, so both have to change (Section 6 of `docs/design/roadmap.md`).

### 6.4. USB Audio

The first version sends the stereo master, which fm1-rust supports. Ten channels need a new driver and fit in a full-speed packet (Section 6 of `docs/research/feasibility.md`).

### 6.5. Note Effects

This section is a proposal, except where it cites an owner decision. Each track has a chain of note effects between its note sources and its instrument. The note sources are the sequencer, the keys, and MIDI.

The chain is portable code in `vave-seq`. It allocates nothing and runs on the sequencer's clock, so an arpeggio stays in time with the steps. The user can switch off each effect, and the order is fixed:

1. Latch
2. Chords
3. Arpeggiator
4. Strum
5. Note repeats and bouncing repeats
6. Randomize/humanize
7. Key and mode
8. Tuning

Randomize/humanize comes before key and mode, and the tuning comes last, so a randomized pitch still lands in the key and gets the pitch that the tuning gives it. Chords come earlier but read the key and mode to choose their notes.

The sequencer records before the first effect (OD-28), so recorded notes pass through the chain on playback, and a changed effect also changes how they sound.

The chain of a drum kit or sampler track holds only latch, note repeats, bouncing repeats, and randomize/humanize (OD-33). It has no key, mode, or tuning, so a randomized pitch there follows none.

Randomize/humanize varies velocity through the per-note level, and timbre through the per-note parameter that depends on the engine (OD-16). It can only delay a live note, because the note has no earlier time at which it could play. A note from the sequencer can also play early if the sequencer reads ahead.

Chords, and repeats or arpeggio notes that overlap, need more voices. These voices count against the voice budget of the track, which is open for the synthesizer (question 4 in Section 10).

The parameters of the note effects are parameters of the track, so a modulator slot can drive the numeric ones (OD-14) and a clip can automate them all. CPU1 evaluates modulation (Section 6.1) and CPU0 runs the note effects. Section 7.1 of `docs/design/sequencer.md` proposes how the modulated values reach CPU0.

### 6.6. Pitch and Tuning

This section is a proposal, except where it cites an owner decision. The project format and the engine interface store and pass pitch as a scale degree or a note, plus a fine offset. Neither holds pitch as a whole semitone alone.

This applies from their first version, although the note effects come later (Section 6 of `docs/design/roadmap.md`). Otherwise tunings would need a change of the project format.

A tuning holds 12 offsets per octave, one for each semitone above the key, so it can express quarter tones and other unequal intervals. It is the last step of the chain, so the other note effects work on notes or degrees.

The built-in tunings are tables in `vave-seq`. A tuning that the user edits is stored in the project (OD-30), so the first project format reserves a place for it, or a later format version adds one.

The tuning is a note effect that each track sets for itself (OD-45). Switched off, it leaves equal temperament. PROP-15 proposes which key and mode a track uses, because the project, a scene, and the track can each set them (OD-29, OD-32). PROP-16 covers a change of key, mode, or tuning while a note sounds.

Section 8 of `docs/design/sequencer.md` proposes the tables for the first maqamat, with their sources. Intonation data needs a cited source before it enters the firmware. The source must name the region that it describes, because intonation varies by region.

### 6.7. Glide

Glide belongs to the synthesizer and is not a note effect (OD-27). The proposal places it in `vave-engine`, where a voice moves from the tuned pitch of the previous note to that of the new one.

The glide time and the glide curve are parameters of the track, so a clip can automate them, and the time can also be modulated (Section 6.2). A time of 0 switches glide off (proposal). The curve is one of two at first (OD-47): linear in pitch, or an exponential approach to the new pitch. Glide belongs to M6 (OD-46). Section 7.4 of `docs/design/sequencer.md` proposes which notes glide and from which pitch.

## 7. Memory

### 7.1. RAM

The design uses the lower figure of 464 KiB. This split is a proposal for the benchmark:

| Use | KiB |
| --- | --- |
| Tracks: voices, inserts, and modulation, 32 KiB for each of 4 | 128 |
| Reverb | 32 |
| Delay, about 1 s of stereo at 22.05 kHz, 16-bit | 88 |
| Open project | 48 |
| Second project, for switching without a stop (OD-118) | 15 |
| Audio, USB, and screen buffers | 40 |
| Code that runs from RAM | 64 |
| Stacks and system | 32 |
| Loops of the metal oscillators for both drum kits (Section 4.3.3 of `docs/design/engine.md`) | 15 |
| Reserve | 2 |

The second project takes 15,060 bytes (calculated, Section 7.9 of `docs/design/project-format.md`), and its own row is a proposal. That section counts it in the free part of the 48 KiB of the open project instead. If it goes there, the 15 KiB of the row return to the reserve. The row leaves only 2 KiB of reserve beside the loops for the cymbal, so the free part is the better place (inferred).

Of the 48 KiB for the open project, 30,556 bytes have a use so far, with 4,156 bytes for the history of the undo (Section 4 of `docs/design/sequencer.md`).

The main code has a stack of 16 KiB, and the interrupts have one of 4 KiB directly below it. `crates/vave-firmware/stacks.ld` sets both sizes and fails the build if the static data reaches the stacks. The kernels already fill three quarters of a stack of 8 KiB, and rendering on CPU0 (PROP-4) comes on top of the main loop. The interrupts use little, because none of them renders (Section 6.1). `just check-device-stack-depth` reports the use of both stacks (Section 5 of `docs/design/device-toolchain.md`). CPU1 needs a stack of its own, which has to fit into the other 12 KiB of the row.

### 7.2. Flash

| Use | KiB |
| --- | --- |
| Code and tables | 528 |
| Samples | 240 |
| Free | 16 |
| Projects | 80 |
| Total, `0x04000..0xDC000` | 864 |

The sample figure comes from the owner (OD-21), and the figure for projects follows from their number (OD-58). Two C firmwares have images of 492 and 563 KiB (Section 5.1 of `docs/research/feasibility.md`), so code size is a constraint and CI reports the size of each device image.

The projects take the top of the area, `0xC8000..0xDC000` (proposal). It is the only range that the running firmware may write (Section 9.2 of `docs/design/device-access.md`).

The owner wants the 16 KiB that a fifth project would have taken to be used elsewhere (OD-58). They lie directly below the projects, in `0xC4000..0xC8000`, where they join the samples or the code without a gap. Freeing the top instead would leave a gap that only projects border on.

The recommended use is samples, because 16 KiB hold about 1.5 s more at 22.05 kHz in 4 bits, or 2.0 s in 3 bits (calculated from Section 5.2 of `docs/research/feasibility.md`). The alternative is code, if the image grows beyond 528 KiB. The choice can wait until the size of the image is known (question 15 in Section 10).

The 80 KiB for drum hits in the next paragraph hold this set (proposal, sizes calculated for 4-bit blocks of 256 bytes):

| Recordings | Content | Bytes |
| --- | --- | --- |
| 909 | Closed hi-hat at 44.1 kHz, open hi-hat, the whole crash of 1.22 s, and 1.20 s of the ride | 36,096 |
| LinnDrum | 12 sounds, with 0.7 s of the crash and 0.8 s of the ride | 44,544 |
| 808 | Maracas at 44.1 kHz | 768 |
| Free | | 512 |

All other sounds of the 808 and 909 come from the drum models (OD-93). Without a synthesized clap and closed hi-hat of the 808, their recordings would take 6,656 bytes, and the crash and the ride of the 909 would have to end after 0.9 s.

With the free space, samples would have 256 KiB. The proposed split is 176 KiB for breaks and 80 KiB for drum hits. The bars of OD-65 last 21.7 s. In the 3-bit format, they take 177.6 KiB at 22.05 kHz and 175.9 KiB at a common rate of 21.82 kHz (calculated with `vave-samples`). The rate of each recording differs from this by up to 0.5%, because it fills whole blocks:

| Recording | Seconds | Rate in Hz | KiB |
| --- | --- | --- | --- |
| Amen, bars 2 to 4 | 5.21 | 21,819 | 42.19 |
| Think, bar 1 | 2.12 | 21,873 | 17.25 |
| Think, bar 7 | 2.10 | 21,920 | 17.06 |
| Soul Pride, bars 3 and 4 | 3.56 | 21,869 | 28.88 |
| Apache, bar 2 | 2.08 | 21,806 | 16.88 |
| Hot Pants, bars 1 and 2 | 4.25 | 21,761 | 34.31 |
| Funky Drummer, bar 1 | 2.39 | 21,776 | 19.31 |

Bars that follow each other stay one recording. `assets/breaks/breaks.bin` holds the seven recordings one after the other, in the order of the table, and `breaks.tsv` beside it holds their numbers. `just check-breaks` fails if the directory holds anything other than these two files, their licence note, and `SHA256SUMS`. It also compares the checksums of the first three and decodes every block. No other recording is in this repository, and the files that the breaks were cut from are not. The public firmware contains the breaks, with a disclaimer (OD-115).

A loop has the right length if it equals the time from its first kick to the kick after its end. The next table compares the first cuts, which the owner heard, with that time (measured by this project from the peaks of the kick, to about 1 ms):

| Recording | New start in s | New end in s | Error of the first cut |
| --- | --- | --- | --- |
| Amen, bars 2 to 4 | 1.7588 | 6.9664, end of the file | -0.5 ms |
| Think, bar 1 | 0 | 2.1241 | -9.9 ms |
| Think, bar 7 | 12.7064 | 14.8028, end of the file | +7.2 ms |
| Soul Pride, bars 3 and 4 | 3.5790 | 7.1351, end of the file | 0 ms |
| Apache, bar 2 | 2.0723 | 4.1566 | -1.6 ms |
| Hot Pants, bars 1 and 2 | 0 | 4.2467, end of the file | 0 ms |
| Funky Drummer, bar 1 | 0 | 2.3886 | -0.8 ms |

- A negative error means that the loop repeats too early. The two large ones came from a correction that moved one end of a cut and not the other.
- Where a cut ends with the file, no next kick exists. The error then assumes that the whole file is a loop of the right length.
- Hot Pants may still repeat too early. Its last three hits lie 6 to 19 ms closer to the end of the file than the same hits of bar 1 lie to the next kick. The drummer or the cut of the file can be the cause. The recording stays as it is unless the owner hears a fault.

### 7.3. Saving

`docs/design/project-format.md` specifies the format and the project store. These are the main points:

- The project store writes a project to a free place and marks it valid last, so a power cut leaves the old copy intact. The store has 5 places of 4 sectors each, 4 for the projects and 1 free.
- The firmware saves on request, and by default when the user opens another project (OD-59). The setting that makes it ask first belongs to no project, and its place in flash is open (question 10 in Section 6 of `docs/design/interface.md`).
- Each stored project has one header with the format version, the length of the body, and a CRC each for the header and the body.
- After the first save since the start, a project is written again only if it has changed, to limit flash wear.
- Nothing is written while audio plays, until a test on the unit shows that sliced erase causes no underrun.

## 8. FFT Unit

No firmware was found that uses the FFT unit for audio (Section 7 of `docs/research/feasibility.md`). The proposal starts with a spectrum display, where a wrong result does no harm. A test for time-stretch follows, with a software FFT as the reference on the host.

Jobs from two cores run one at a time, so one core owns the FFT unit.

## 9. Testing

| Level | Shows | Does not show |
| --- | --- | --- |
| Host tests | Correct DSP, sequencing, and project handling | Target code generation, speed |
| Emulator library, through the runner | The same results from target code as on the host | The chip's own `f32` arithmetic, speed |
| Emulator | The package boots, draws, answers USB MIDI, and produces audio | Device speed, exact FFT results, some resets |
| The unit | Speed, stability, and sound | - |

A test that compares host and target output guards against wrong code from the young compiler (Section 2.2 of `docs/research/rust-toolchain.md`). The instruction set simulator of pi32v2-isa is an occasional second opinion on that comparison, because it is much slower (Section 5 of `docs/design/device-toolchain.md`).

## 10. Open Questions

Answered questions are removed. The others keep their numbers, because other documents cite them.

- Question 4: How many voices does each synthesizer track have? Section 4.4 of `docs/design/engine.md` proposes at most 4.
- Question 5: How do samples other than the preloaded breaks (OD-115) get onto the unit: built into the package, or sent over USB?
- Question 6: Which USB identifier does the firmware use? `1209:0001` is a default that many firmwares share. The firmware uses it for now, so a host tool must not rely on it (Section 5.2 of `docs/design/recovery-core.md`).
- Question 7: How large are the pools of notes and lanes? Section 4 of `docs/design/sequencer.md` proposes 512 notes and 16 lanes of 64 steps, and Section 4 of `docs/design/project-format.md` calculates that 4 projects with full pools fit in flash.
- Question 8: Which parts of WaveGraph become dependencies?
- Question 9: How does the interface reach every feature with 27 keys, 14 buttons, and 7 encoders? The planning of OD-48 answers this, and `docs/design/interface.md` holds its results so far.
- Question 11: How do modulated values reach the note effects, which run on CPU0 while CPU1 evaluates modulation? Section 7.1 of `docs/design/sequencer.md` proposes an answer.
- Question 14: Which interface modes are there (OD-34, planned as OD-48 states), and which performance effects, if any, does the performance mode have? The owner's example for the effects is "loaf breaker", which no document here describes. On 2026-12-24, the owner said about the effects: "Not sure yet. Let's come back to this later". (Owner)
- Question 15: What are the free 16 KiB of flash used for (OD-58)? Section 7.2 recommends samples. (Owner)
- Question 16: How do the breaks lie in flash beside the program? They are not under the licence of the firmware, so they stay a file of their own and no data in a source file. The choice is between a place of their own, which the build puts behind the code and the firmware finds by a fixed address or a small header with a checksum, and a part of the image that the linker includes. The first one leaves the breaks alone when only the code changes. The design of the flash storage answers this, with the limits of the flash gate for what a package may write.

## 11. Security Considerations

The firmware has no network function. It leaves the radio off (proposal), so an attacker needs a USB or MIDI connection or a crafted project file.

- Project and sample data are untrusted, including the tunings in a project. `vave-project` checks every length, index, and version before use, and a bad record is reported and never loaded in part.
- USB MIDI and SysEx messages are untrusted. Parsers have fixed limits and do not panic.
- The update path accepts packages with no signature, as every FM-1 firmware found does. Anyone with USB access can replace the firmware. That risk is accepted.
- Unsafe code is confined to hardware crates. Each block states why it is sound.
- The compiler, LLVM, and board support come from few maintainers. Versions and checksums are pinned, which detects a changed file and not a malicious release.

## 12. Operational Considerations

- Overload: a voice ends before a new note would exceed the budget of its core, and the budget of a core falls after a block that took more than its limit (Section 10.1 of `docs/design/engine.md`, a proposal). The missed blocks are counted and logged.
- Crash: the watchdog resets the unit, and repeated failed boots put it into download mode (Section 9.1 of `docs/design/device-access.md`).
- Loudness: output starts muted, rises by a ramp, and passes the limiter.
